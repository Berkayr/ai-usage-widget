//! Reads the enabled providers and keeps the shared snapshot current.
use crate::config::{self, Unreadable};
use crate::display_privacy::private_snapshot;
use crate::forecast::{attach_forecasts, snapshot_content};
use crate::json::{Object, Value};
use crate::limit_meters::{is_reset_credits, project_limit_meters};
use crate::notifications::{pending_events, record_refresh};
use crate::obj;
use crate::paths::{atomic_json, data_path, desktop_settings, env, lock, read_store, remove_if_present, setting_enabled};
use crate::process::which;
use crate::providers::{PROVIDERS, agy, codex_executable, estimate_expired_windows};
use crate::quota_history::{local_day, summaries};
use crate::samples::{SAMPLE_FILE, SeriesKey, append_observations, capture, date};
use crate::schema::{account_key, snapshot, unavailable};
use crate::service_status;
use crate::time::Stamp;
use crate::value::{first_truthy, is_encodable, is_writable, truthy};
use std::collections::HashSet;
use std::io;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum Error {
    Settings(Unreadable),
    Io(io::Error),
}

impl From<Unreadable> for Error {
    fn from(error: Unreadable) -> Self {
        Self::Settings(error)
    }
}
impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

fn stored_snapshot() -> Object {
    read_store(&data_path("snapshot.json")).unwrap_or_default()
}

fn record<'a>(snapshot: &'a Object, id: &str) -> Option<&'a Object> {
    snapshot.field("providers").objects().rfind(|provider| provider.text("id") == Some(id))
}

/// Read every enabled provider; the skipped ones keep their stored record.
pub fn collect(skip: &HashSet<&str>) -> Result<Object, Unreadable> {
    let config = config::load()?;
    let previous = stored_snapshot();
    let mut ordered: Vec<_> = PROVIDERS.iter().collect();
    ordered.sort_by_key(|meta| config.provider(meta.id).map_or(999, |settings| settings.order));
    let read = |meta: &&crate::providers::Meta| {
        let mut result = if config.is_enabled(meta.id) {
            let prior = record(&previous, meta.id);
            let kept = prior.filter(|_| skip.contains(meta.id)).cloned();
            let mut result = kept.unwrap_or_else(|| meta.read(prior));
            if truthy(result.field("stale")) || result.text("state") == Some("STALE") {
                result = estimate_expired_windows(&result);
            }
            let meters = project_limit_meters(&result);
            result.with("limit_meters", meters)
        } else {
            unavailable(meta, "DISABLED", None)
        };
        result.remove("service_status");
        result.with("category", meta.category).with("experimental", meta.experimental).with("auth", meta.auth)
    };
    let mut records: Vec<Object> = ordered.iter().map(read).collect();
    if service_status::is_enabled() {
        service_status::attach_cached(&mut records);
    }
    Ok(snapshot(records))
}

/// The snapshot as it may be shown on a shared screen.
pub fn printable(snapshot: Object) -> Object {
    if setting_enabled(&desktop_settings(), "privacy", "hide_account") { private_snapshot(&snapshot, false) } else { snapshot }
}

fn map_providers(snapshot: Object, change: impl FnMut(Object) -> Object) -> Object {
    let mut change = change;
    let Some(providers) = snapshot.field("providers").as_array() else { return snapshot };
    let providers = providers.iter().map(|provider| match provider {
        Value::Object(provider) => change(provider.clone()).into(),
        other => other.clone(),
    });
    let providers: Vec<Value> = providers.collect();
    snapshot.with("providers", providers)
}

/// A newer stored reading can bring back reset grants the user no longer allows reading.
fn without_forbidden_grants(snapshot: Object) -> Object {
    let has_grants = |p: &Object| p.field("limit_meters").as_array().is_some_and(|meters| meters.iter().any(is_reset_credits));
    let is_affected = record(&snapshot, "claude").is_some_and(has_grants);
    if !is_affected || config::load_or_default().provider("claude").is_some_and(|settings| settings.reset_grants) {
        return snapshot;
    }
    map_providers(snapshot, |mut provider| {
        if provider.text("id") == Some("claude")
            && let Some(Value::Array(meters)) = provider.get_mut("limit_meters")
        {
            meters.retain(|meter| !is_reset_credits(meter));
        }
        provider
    })
}

fn with_quota_history(snapshot: Object, summaries: &Object) -> Object {
    map_providers(snapshot, |mut provider| {
        provider.remove("quota_history");
        let summary = provider.text("id").and_then(|id| summaries.get(id));
        match summary.filter(|_| provider.text("state") != Some("DISABLED")) {
            Some(summary) => provider.with("quota_history", summary),
            None => provider,
        }
    })
}

fn is_writable_row(row: &Object) -> bool {
    row.iter().all(|(key, value)| is_encodable(key) && is_writable(value))
}

/// Keep single windows that were measured later than the new record's.
fn with_newer_rows(old: &Object, mut result: Object) -> Object {
    if account_key(old) != account_key(&result) {
        return result;
    }
    let incoming = result.clone();
    for field in ["windows", "meters", "limit_meters"] {
        let (Some(rows), Some(_)) = (incoming.field(field).as_array(), old.field(field).as_array()) else { continue };
        let newest = |row: &Object| {
            let key = SeriesKey::of_row(&incoming, row);
            let earlier = old.field(field).objects().rfind(|earlier| SeriesKey::of_row(old, earlier) == key)?;
            let stored = capture(old, earlier, None)?;
            let is_newer = stored > capture(&incoming, row, None)? && is_writable_row(earlier);
            is_newer.then(|| earlier.clone().with("captured_at", stored.iso()))
        };
        let rows = rows.iter().map(|row| row.as_object().and_then(newest).map_or_else(|| row.clone(), Value::from));
        result.set(field, rows.collect::<Vec<Value>>());
    }
    result
}

/// Another process may have stored a later measurement while this one was reading.
fn with_newer_readings(prior: &Object, result: Object) -> Object {
    let captured = |p: &Object| first_truthy(["captured_at", "last_success_at"].map(|key| p.field(key))).and_then(date);
    if date(prior.field("generated_at")).is_none() || prior.field("providers").as_array().is_none() {
        return result;
    }
    map_providers(result, |provider| {
        let id = provider.text("id").filter(|_| provider.text("state") != Some("DISABLED"));
        let Some(old) = id.and_then(|id| record(prior, id)) else { return provider };
        let is_newer = captured(old).zip(captured(&provider)).is_some_and(|(stored, incoming)| stored > incoming);
        if !is_newer {
            return with_newer_rows(old, provider);
        }
        if !is_writable_row(old) {
            return provider;
        }
        if provider.text("state") == Some("OK") && !truthy(provider.field("stale")) {
            return old.clone();
        }
        // An availability failure can be new even when its fallback reading is older.
        let keys = ["captured_at", "last_success_at", "windows", "meters", "limit_meters"];
        let kept = keys.iter().filter_map(|key| Some((key, old.get(key)?)));
        kept.fold(provider, |provider, (key, value)| provider.with(key, value))
    })
}

/// The stored snapshot, and the new readings before older or newer ones were merged in.
struct Stored {
    snapshot: Object,
    observed: Object,
}

/// Leaves the file untouched when only computation stamps changed, so watchers stay quiet.
fn store_snapshot(mut observed: Object) -> io::Result<Stored> {
    let now = Stamp::now();
    let path = data_path("snapshot.json");
    let _lock = lock(&path)?;
    let prior = stored_snapshot();
    let (samples, daily) = append_observations(observed.field("providers"), now);
    attach_forecasts(&mut observed, now, samples.as_deref());
    let result = without_forbidden_grants(with_newer_readings(&prior, observed.clone()));
    let history = local_day(now.epoch()).map(|today| summaries(&daily, today)).unwrap_or_default();
    let result = with_quota_history(result, &history);
    if prior.text("generated_at").is_some() && snapshot_content(&prior) == snapshot_content(&result) {
        return Ok(Stored { snapshot: prior, observed });
    }
    atomic_json(&path, &result.clone().into())?;
    Ok(Stored { snapshot: result, observed })
}

pub struct Refresh {
    pub snapshot: Object,
    /// Alerts waiting for delivery.
    pub events: Vec<Object>,
}

/// Collect, store and evaluate notifications. The caller delivers the events.
pub fn refresh(skip: &HashSet<&str>) -> Result<Refresh, Error> {
    let Stored { snapshot, observed } = store_snapshot(collect(skip)?)?;
    if record_refresh(&observed, Stamp::now()).is_err() {
        eprintln!("Unable to update notification state.");
    }
    Ok(Refresh { snapshot, events: pending_events() })
}

/// Refresh from a short-lived process; slow follow-up work continues in the background.
pub fn write_snapshot(skip: &HashSet<&str>) -> Result<Object, Error> {
    let Refresh { snapshot, events } = refresh(skip)?;
    service_status::schedule(snapshot.field("providers"));
    if crate::notification_delivery::spawn_delivery(&events).is_err() {
        eprintln!("Unable to start notification delivery.");
    }
    Ok(snapshot)
}

/// Waiting time of one provider in the daemon.
#[derive(Clone, Copy)]
struct Turn {
    backoff: u64,
    due: Instant,
}

/// Refresh forever. A failing provider waits on its own; the others keep the interval.
pub fn daemon(interval: u64) -> ! {
    let mut turns = PROVIDERS.each_ref().map(|meta| (meta.id, Turn { backoff: 0, due: Instant::now() }));
    loop {
        let now = Instant::now();
        let skip: HashSet<&str> = turns.iter().filter(|(_, turn)| turn.due > now).map(|(id, _)| *id).collect();
        let Ok(snapshot) = write_snapshot(&skip) else {
            std::thread::sleep(Duration::from_secs(interval.clamp(30, 1800)));
            continue;
        };
        for (id, turn) in turns.iter_mut().filter(|(id, _)| !skip.contains(id)) {
            let state = record(&snapshot, id).and_then(|record| record.text("state"));
            let is_healthy = matches!(state, None | Some("OK" | "STALE" | "DISABLED"));
            turn.backoff = if is_healthy { 0 } else { (turn.backoff * 2).clamp(30, 1800) };
            turn.due = now + Duration::from_secs(turn.backoff);
        }
        std::thread::sleep(Duration::from_secs(interval));
    }
}

/// Delete the pace history and the stored quota history.
pub fn purge_pace() -> io::Result<()> {
    let path = data_path("snapshot.json");
    let _lock = lock(&path)?;
    {
        let samples = data_path(SAMPLE_FILE);
        let _lock = lock(&samples)?;
        remove_if_present(&samples)?;
    }
    let prior = stored_snapshot();
    let cleaned = with_quota_history(prior.clone(), &Object::new());
    if cleaned != prior {
        atomic_json(&path, &cleaned.into())?;
    }
    remove_if_present(&data_path("pace-log.jsonl"))?;
    remove_if_present(&data_path("pace-state.json"))
}

/// Provider states and program paths for troubleshooting; `live` contacts the providers.
pub fn doctor(live: bool) -> Result<Object, Unreadable> {
    let config = config::load()?;
    let previous = stored_snapshot();
    let now = Stamp::now();
    let providers = PROVIDERS.iter().map(|meta| {
        let enabled = config.is_enabled(meta.id);
        let prior = record(&previous, meta.id);
        let result = match prior {
            _ if !enabled => obj! { "state" => "DISABLED" },
            prior if live => meta.read(prior),
            prior => prior.cloned().unwrap_or_default(),
        };
        let captured = date(result.field("captured_at")).filter(|captured| *captured <= now);
        obj! {
            "id" => meta.id, "detected" => meta.detect(), "enabled" => enabled, "state" => result.field("state"),
            "source" => result.field("source"), "age_seconds" => captured.map(|captured| now.since(captured) as i64),
        }
    });
    let providers: Vec<Object> = providers.collect();
    let shown = |path: Option<std::path::PathBuf>| path.map(|path| path.to_string_lossy().into_owned());
    let program = shown(std::env::current_exe().ok());
    // The key names predate the native collector; the desktop app shows them.
    let paths = obj! {
        "python" => program.clone(), "module" => program, "codex" => shown(codex_executable()), "agy" => shown(agy()),
        "gh" => shown(which("gh")), "python_override" => env("QUOTACORE_PYTHON"), "runtime_source" => "native",
        "python_version" => crate::VERSION,
    };
    Ok(obj! { "version" => crate::VERSION, "providers" => providers, "live" => live, "paths" => paths })
}
