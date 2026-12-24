//! Decides quota notifications from the saved settings and fresh observations.
use crate::json::{Object, Value};
use crate::limit_meters::Pool;
use crate::obj;
use crate::paths::{atomic_json, config_dir, data_path, desktop_settings, lock, random_id, read_object, read_store};
use crate::schema::{account_key, canonical_window_id, identity_digest};
use crate::time::Stamp;
use crate::value::{first_truthy, integer, plain_number, truthy};
use crate::{forecast::window_length, samples::date};
use std::collections::{BTreeSet, HashSet};
use std::io::{self, ErrorKind};
use std::path::Path;

const STATE_FILE: &str = "notification-state.json";
const BACKUP_FILE: &str = "notification-state.backup.json";
const PENDING: &str = "_pending";
const REVISION: &str = "_revision";
const RECOVERING: &str = "_recovering";
pub const WEBHOOK_TARGET_KEY: &str = "notification_webhook_target";
pub const KINDS: [&str; 4] = ["threshold", "forecast", "reset", "use_or_lose"];
const MAX_AGE: f64 = 600.0;
const MAX_FORECAST_MINUTES: f64 = 30.0 * 1440.0;
const SAFE_WINDOW_LABELS: [&str; 6] =
    ["Chat", "Premium interactions", "Tool calls (monthly)", "Monthly spend", "Credits", "Extra window"];

fn object(value: &Value) -> Object {
    value.as_object().cloned().unwrap_or_default()
}

fn clock(value: &Value) -> Option<i64> {
    let (hours, minutes) = value.as_str()?.split_once(':')?;
    let two_digits = |part: &str| part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit());
    let part = |part: &str, below: i64| part.parse::<i64>().ok().filter(|value| two_digits(part) && *value < below);
    Some(60 * part(hours, 24)? + part(minutes, 60)?)
}

/// Whether the local time falls into the user's quiet hours, which may cross midnight.
pub fn is_quiet(options: &Object, now: Stamp) -> bool {
    let hours = || Some((clock(options.field("quiet_start"))?, clock(options.field("quiet_end"))?, now.local()?));
    let Some((start, end, now)) = hours() else { return false };
    let current = now.minute_of_day();
    if start < end { (start..end).contains(&current) } else { start != end && (current >= start || current < end) }
}

fn is_fresh(stamp: Option<Stamp>, now: Stamp) -> bool {
    stamp.is_some_and(|stamp| (0.0..=MAX_AGE).contains(&now.since(stamp)))
}

fn is_unreliable(row: &Object) -> bool {
    ["stale", "cached", "estimated", "unknown"].iter().any(|flag| truthy(row.field(flag)))
        || matches!(row.text("source"), Some("cache" | "cached" | "estimated" | "unknown"))
}

fn has_text(list: &Value, text: &str) -> bool {
    list.as_array().is_some_and(|items| items.iter().any(|item| item.as_str() == Some(text)))
}

/// The pool a limit belongs to, as shown in the widgets.
#[derive(Clone)]
struct Card {
    provider: String,
    pool: String,
    extra: bool,
}

impl Card {
    fn read(value: &Value) -> Option<Self> {
        match value.as_array()? {
            [Value::Str(provider), Value::Str(pool), Value::Bool(extra)] => {
                Some(Self { provider: provider.clone(), pool: pool.clone(), extra: *extra })
            }
            _ => None,
        }
    }
    fn encode(&self) -> Value {
        vec![Value::from(self.provider.as_str()), self.pool.as_str().into(), self.extra.into()].into()
    }
}

/// What every widget shows; a limit hidden in all of them never alerts.
struct Visibility {
    hidden: Value,
    widgets: Vec<Object>,
}

impl Visibility {
    fn new(settings: &Object) -> Self {
        const KEYS: [&str; 4] = ["limitVisibility", "showExtraWindows", "shape", "widgetProviders"];
        let main: Object = KEYS.iter().map(|key| ((*key).to_owned(), settings.field(key).clone())).collect();
        let mut widgets = vec![main.clone()];
        for widget in settings.field("widgets").objects() {
            let overrides = widget.field("overrides");
            let changed = KEYS.iter().filter_map(|key| Some((key, overrides.as_object()?.get(key)?)));
            widgets.push(changed.fold(main.clone(), |widget, (key, value)| widget.with(key, value)));
        }
        Self { hidden: settings.field("hiddenProviders").clone(), widgets }
    }

    fn shows(&self, card: &Card) -> bool {
        let name = format!("{}~{}", card.provider, card.pool);
        let selected = |widget: &&Object| {
            let selection = widget.field("widgetProviders");
            let is_single = matches!(widget.text("shape"), Some("pill" | "circle")) && selection.as_array().is_some();
            !is_single || has_text(selection, &card.provider) || has_text(selection, &name)
        };
        let shown = |widget: &Object| match widget.field("limitVisibility").field(&format!("{}/{}", card.provider, card.pool)) {
            Value::Bool(choice) => *choice,
            _ => !card.extra || widget.field("showExtraWindows").is_true(),
        };
        let is_hidden = has_text(&self.hidden, &card.provider) || has_text(&self.hidden, &name);
        !is_hidden && self.widgets.iter().filter(selected).any(shown)
    }
}

struct Limit<'a> {
    key: String,
    card: Card,
    label: &'static str,
    window: &'a Object,
    used: f64,
    captured: Stamp,
    reset: Option<Stamp>,
}

fn provider_limits<'a>(provider: &'a Object, visibility: &Visibility, now: Stamp) -> Vec<Limit<'a>> {
    let meta = provider.text("id").and_then(crate::providers::find);
    let stamp = first_truthy(["captured_at", "last_success_at"].map(|key| provider.field(key))).and_then(date);
    let Some(meta) = meta.filter(|_| provider.text("state") == Some("OK") && !is_unreliable(provider) && is_fresh(stamp, now))
    else {
        return Vec::new();
    };
    let account = account_key(provider);
    let limit = |window: &'a Object| {
        let pool = Pool::of(provider, window);
        let extra = !pool.is_main() || truthy(window.field("hidden_by_default")) || truthy(window.field("limit_extra"));
        let card = Card { provider: meta.id.to_owned(), pool: pool.id, extra };
        let used = plain_number(window.field("used_percent")).filter(|used| (0.0..=100.0).contains(used))?;
        let captured = window.get("captured_at").map_or(stamp, date).filter(|stamp| is_fresh(Some(*stamp), now))?;
        let reset = match window.field("resets_at") {
            Value::Null => None,
            value => Some(date(value).filter(|reset| *reset > now)?),
        };
        let identity = first_truthy(["limit_identity", "id"].map(|key| window.field(key)))?.as_str()?;
        if is_unreliable(window) || !visibility.shows(&card) {
            return None;
        }
        let identity = if card.pool == "main" { canonical_window_id(meta.id, identity) } else { identity };
        let parts = vec![meta.id.into(), card.pool.as_str().into(), identity.into(), account.clone().into()];
        Some(Limit { key: identity_digest(parts), card, label: meta.label, window, used, captured, reset })
    };
    provider.field("windows").objects().filter_map(limit).collect()
}

/// Provider-supplied names can contain account identifiers, so only known ones are shown.
fn window_label(window: &Object, length: Option<i64>) -> String {
    if let Some(label) = window.text("label").filter(|label| SAFE_WINDOW_LABELS.contains(label)) {
        return label.to_owned();
    }
    let units = [("day", 1440), ("hour", 60), ("minute", 1)];
    let named = length.filter(|length| *length > 0).and_then(|length| {
        let (unit, minutes) = units.into_iter().find(|(_, minutes)| length % minutes == 0)?;
        Some(format!("{}-{unit} limit", length / minutes))
    });
    let fallback = if window.text("kind") == Some("model") { "Model quota" } else { "Quota" };
    named.unwrap_or_else(|| fallback.to_owned())
}

fn thresholds(options: &Object) -> BTreeSet<i128> {
    match options.field("thresholds").as_array() {
        Some(levels) => levels.iter().filter_map(integer).filter(|level| (1..=100).contains(level)).collect(),
        None => BTreeSet::from([70, 90, 100]),
    }
}

fn is_forecast_due(limit: &Limit, remaining: f64, lead: f64, now: Stamp) -> bool {
    let Some(forecast) = limit.window.field("forecast").as_object() else { return false };
    let computed = date(forecast.field("computed_at"));
    let minutes = match plain_number(forecast.field("minutes_to_limit")) {
        Some(minutes) if minutes >= MAX_FORECAST_MINUTES => plain_number(forecast.field("uncapped_minutes_to_limit")),
        minutes => minutes,
    };
    let is_usable = limit.used > 0.0
        && limit.used < 100.0
        && matches!(forecast.text("method"), Some("recent" | "window_avg"))
        && matches!(forecast.field("will_last"), Value::Bool(false))
        && !is_unreliable(forecast)
        && is_fresh(computed, now);
    let (Some(minutes), Some(computed), true) = (minutes, computed, is_usable) else { return false };
    let until = if minutes == 0.0 { 0.0 } else { minutes - now.since(computed) / 60.0 };
    until >= 0.0 && until < remaining && remaining - until >= lead
}

type Selected = Vec<(&'static str, Option<i128>)>;

/// Crossed levels, and whether a reached limit waits for the quiet hours to end.
fn threshold_events(options: &Object, previous: f64, used: f64, quiet: bool, pending: bool) -> (Selected, bool) {
    let mut events = Vec::new();
    let mut is_deferred = false;
    if options.field("threshold").is_true() {
        for level in thresholds(options) {
            let bound = level as f64;
            if used < bound || !(previous < bound || (level == 100 && pending)) {
                continue;
            }
            if !quiet {
                events.push(("threshold", Some(level)));
            } else if level == 100 {
                is_deferred = true;
            }
        }
    }
    (events, is_deferred)
}

struct Evaluation {
    events: Selected,
    state: Object,
    length: Option<i64>,
    /// The previous period is over, so alerts about it are obsolete.
    ended: bool,
}

/// Compare one limit with its stored state; `None` when a newer reading was already evaluated.
fn evaluate(limit: &Limit, prior: &Object, options: &Object, now: Stamp) -> Option<Evaluation> {
    let Limit { used, captured, reset, .. } = *limit;
    if date(prior.field("captured")).is_some_and(|old| captured < old && old <= now) {
        return None;
    }
    let old_reset = date(prior.field("reset"));
    // Before the previous deadline, a revised reset timestamp still describes the same period.
    let past_deadline = old_reset.is_some_and(|old| old <= captured);
    let rolled = past_deadline && reset > old_reset;
    let previous = plain_number(prior.field("used"));
    let pre_reset = plain_number(prior.field("pre_reset_used"));
    let quiet = is_quiet(options, now);
    let start = if rolled && pre_reset.is_none() { 0.0 } else { previous.unwrap_or(used) };
    let was_pending = !rolled && prior.field("pending_100").is_true();
    let (mut events, pending) = threshold_events(options, start, used, quiet, was_pending);
    let has_fired = |kind: &&&str| !rolled && has_text(prior.field("fired"), kind);
    let mut fired: BTreeSet<&str> = KINDS.iter().filter(has_fired).copied().collect();
    let old_used = pre_reset.or(previous);
    if rolled && old_used.is_some_and(|used| used >= 50.0) && options.field("reset").is_true() && !quiet {
        events.insert(0, ("reset", None));
    }
    let length = window_length(limit.window);
    if let Some(reset) = reset {
        let remaining = reset.since(now) / 60.0;
        let lead = integer(options.field("forecast_lead_minutes")).filter(|lead| (0..=10080).contains(lead));
        let is_long = length.is_some_and(|length| length >= 1440);
        for (kind, due) in [
            ("forecast", is_forecast_due(limit, remaining, lead.unwrap_or(30) as f64, now)),
            ("use_or_lose", is_long && remaining <= 1440.0 && used < 50.0),
        ] {
            if due && options.field(kind).is_true() && fired.insert(kind) && !quiet {
                events.push((kind, None));
            }
        }
    }
    let mut state = obj! {
        "used" => used, "captured" => captured.iso(), "reset" => reset.or(old_reset).map(Stamp::iso),
        "fired" => fired.into_iter().collect::<Vec<_>>(), "pending_100" => pending,
    };
    if let Some(old_used) = old_used.filter(|_| past_deadline && reset.is_none()) {
        state.set("pre_reset_used", old_used);
    }
    // Usage that fell after the deadline proves the old period ended, even before its new deadline is known.
    let ended = rolled || (past_deadline && reset.is_none() && previous.is_some_and(|previous| used < previous));
    Some(Evaluation { events, state, length, ended })
}

struct Decision {
    /// Each event with the limit and card it belongs to.
    events: Vec<(Object, String, Card)>,
    state: Object,
    renewed: HashSet<String>,
}

fn decide(previous: &Object, snapshot: &Object, settings: &Object, now: Stamp) -> Decision {
    let mut decision = Decision { events: Vec::new(), state: previous.clone(), renewed: HashSet::new() };
    let Some(options) = settings.field("notifications").as_object().filter(|options| options.field("enabled").is_true()) else {
        return decision;
    };
    if !is_fresh(date(snapshot.field("generated_at")), now) {
        return decision;
    }
    let visibility = Visibility::new(settings);
    let limits = snapshot.field("providers").objects().flat_map(|provider| provider_limits(provider, &visibility, now));
    let mut seen = HashSet::new();
    for limit in limits {
        if !seen.insert(limit.key.clone()) {
            continue;
        }
        let Some(result) = evaluate(&limit, &object(previous.field(&limit.key)), options, now) else { continue };
        decision.state.set(&limit.key, result.state);
        if result.ended {
            decision.renewed.insert(limit.key.clone());
        }
        for (kind, level) in result.events {
            let mut event = obj! {
                "provider" => limit.label, "window" => window_label(limit.window, result.length),
                "used_percent" => limit.used, "resets_at" => limit.reset.map(|reset| reset.utc().iso()), "kind" => kind,
            };
            if let Some(level) = level {
                event.set("level", level);
            }
            decision.events.push((event, limit.key.clone(), limit.card.clone()));
        }
    }
    if !seen.is_empty() && decision.state.remove(RECOVERING).is_some_and(|value| truthy(&value)) {
        // Both copies were lost. Establish a fresh baseline without replaying alerts.
        decision.events.clear();
    }
    decision
}

/// Drop queued alerts about a finished period or a limit hidden in every widget.
fn current_deliveries(pending: &Value, visibility: &Visibility, renewed: &HashSet<String>) -> Object {
    let is_current = |entry: &Object| {
        let Some(limit) = entry.get("limit") else { return true };
        let card = Card::read(entry.field("card"));
        limit.as_str().is_some_and(|limit| !renewed.contains(limit)) && card.is_some_and(|card| visibility.shows(&card))
    };
    let entries = pending.as_object().into_iter().flat_map(Object::iter);
    let current = entries.filter(|(_, entry)| entry.as_object().is_some_and(is_current));
    current.map(|(key, entry)| (key.to_owned(), entry.clone())).collect()
}

fn revision(state: &Object) -> i128 {
    integer(state.field(REVISION)).filter(|revision| *revision >= 0).unwrap_or(0)
}

/// The newest readable copy of the state.
fn read_state() -> Object {
    let copies = [STATE_FILE, BACKUP_FILE].map(|name| read_object(&data_path(name)));
    let is_damaged = copies.iter().any(|copy| copy.as_ref().is_err_and(|error| error.kind() != ErrorKind::NotFound));
    let newest = copies.into_iter().flatten().reduce(|a, b| if revision(&b) > revision(&a) { b } else { a });
    let fallback = || {
        if is_damaged {
            obj! { RECOVERING => true }
        } else {
            Object::new()
        }
    };
    let mut state = newest.unwrap_or_else(fallback);
    // Older versions stored readable keys, without an account.
    let legacy: Vec<String> = state.iter().filter(|(key, _)| key.starts_with('[')).map(|(key, _)| key.to_owned()).collect();
    for key in legacy {
        let Ok(Value::Array(mut parts)) = crate::json::parse(&key) else { continue };
        if parts.len() != 3 || parts.iter().any(|part| part.as_str().is_none()) {
            continue;
        }
        parts.push(Value::Null);
        let digest = identity_digest(parts);
        if let Some(value) = state.remove(&key).filter(|_| !state.contains(&digest)) {
            state.set(&digest, value);
        }
    }
    state
}

fn write_state(state: &Object) -> io::Result<()> {
    let update = Value::from(state.clone().with(REVISION, revision(state) + 1));
    atomic_json(&data_path(BACKUP_FILE), &update)?;
    atomic_json(&data_path(STATE_FILE), &update)
}

fn state_path() -> std::path::PathBuf {
    data_path(STATE_FILE)
}

fn queue_events(state: &mut Object, events: Vec<(Object, String, Card)>, settings: &Object) -> io::Result<()> {
    let has_webhook = settings.field("notifications").field("webhook").field("enabled").is_true();
    let channels: &[&str] = if has_webhook { &["desktop", "webhook"] } else { &["desktop"] };
    let secrets = |path: &Path| read_store(path).unwrap_or_default();
    let target = has_webhook.then(|| secrets(&config_dir().join("secrets.json")).field(WEBHOOK_TARGET_KEY).clone());
    let mut pending = object(state.field(PENDING));
    for (event, limit, card) in events {
        let mut entry = obj! { "event" => event, "channels" => channels.to_vec(), "limit" => limit, "card" => card.encode() };
        if let Some(target) = target.as_ref().filter(|target| truthy(target)) {
            entry.set("webhook_target", target);
        }
        pending.set(&random_id()?, entry);
    }
    state.set(PENDING, pending);
    Ok(())
}

/// Evaluate a new snapshot and queue its alerts for delivery.
pub fn record_refresh(snapshot: &Object, now: Stamp) -> io::Result<()> {
    let settings = desktop_settings();
    if !setting_is_on(&settings) {
        return Ok(());
    }
    let _lock = lock(&state_path())?;
    let previous = read_state();
    let Decision { events, mut state, renewed } = decide(&previous, snapshot, &settings, now);
    if let Some(pending) = state.get(PENDING) {
        let pending = current_deliveries(pending, &Visibility::new(&settings), &renewed);
        state.set(PENDING, pending);
    }
    if !events.is_empty() {
        queue_events(&mut state, events, &settings)?;
    }
    if state == previous { Ok(()) } else { write_state(&state) }
}

fn setting_is_on(settings: &Object) -> bool {
    settings.field("notifications").field("enabled").is_true()
}

/// Queued events with the identifiers used to acknowledge them.
pub fn pending_events() -> Vec<Object> {
    let state = read_state();
    let entries = state.field(PENDING).as_object().into_iter().flat_map(Object::iter);
    let events = entries.map(|(key, entry)| Some(entry.field("event").as_object()?.clone().with("_id", key)));
    events.collect::<Option<Vec<_>>>().unwrap_or_default()
}

pub fn acknowledge(id: &str, channel: &str) -> io::Result<()> {
    let _lock = lock(&state_path())?;
    let mut state = read_state();
    let mut pending = object(state.field(PENDING));
    let Some(entry) = pending.get(id).and_then(Value::as_object) else { return Ok(()) };
    let channels = entry.field("channels").as_array().unwrap_or_default();
    let left: Vec<Value> = channels.iter().filter(|name| name.as_str() != Some(channel)).cloned().collect();
    if left.is_empty() {
        pending.remove(id);
    } else {
        let entry = entry.clone().with("channels", left);
        pending.set(id, entry);
    }
    state.set(PENDING, pending);
    write_state(&state)
}

/// The queued delivery, unless it became obsolete.
pub fn pending_delivery(id: &str) -> io::Result<Option<Object>> {
    let _lock = lock(&state_path())?;
    let mut state = read_state();
    let pending = Value::from(object(state.field(PENDING)));
    let current = current_deliveries(&pending, &Visibility::new(&desktop_settings()), &HashSet::new());
    let entry = current.field(id).as_object().cloned();
    let current = Value::from(current);
    if current != pending {
        state.set(PENDING, current);
        write_state(&state)?;
    }
    Ok(entry)
}

/// The events the stored snapshot would trigger now, without recording anything.
pub fn dry_run(now: Stamp) -> Vec<Object> {
    let Ok(snapshot) = read_store(&data_path("snapshot.json")) else { return Vec::new() };
    decide(&read_state(), &snapshot, &desktop_settings(), now).events.into_iter().map(|(event, ..)| event).collect()
}
