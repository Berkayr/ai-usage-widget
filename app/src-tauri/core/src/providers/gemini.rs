//! Gemini quota from snapshots that agy hooks or an explicit refresh wrote. Passive reads never start agy.
use super::Meta;
use super::common::{attach_history, failed_record, has_reading, kind_for};
use crate::json::{self, Object, Value};
use crate::limit_meters::{add_expiries, is_reset_credits, reset_credit_row};
use crate::local_history::{gemini_history, modified, open_regular};
use crate::obj;
use crate::paths::{atomic_json, data_path, env, lock, user_home};
use crate::process::{is_executable, run, which};
use crate::schema::{Record, Window, instant, timestamp, unavailable};
use crate::time::Stamp;
use crate::value::{first_truthy, is_encodable, is_writable, nonblank, number, quota_minutes, slugify, strip, text, truthy};
use std::collections::HashSet;
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const MAX_AGE: f64 = 7.0 * 24.0 * 60.0 * 60.0;

/// Desktop launchers do not normally inherit the user's shell `PATH`.
pub fn agy() -> Option<PathBuf> {
    which("agy").or_else(|| Some(user_home().join(".local/bin/agy")).filter(|path| is_executable(path)))
}

pub fn detect() -> bool {
    agy().is_some()
}

pub fn snapshot_path() -> PathBuf {
    env("QUOTACORE_GEMINI_SNAPSHOT").map_or_else(|| data_path("gemini-kota.json"), PathBuf::from)
}

/// Minutes in a duration such as `5h` or `7d`.
fn window_minutes(value: &Value) -> Option<i128> {
    let text = strip(value.as_str()?).to_lowercase();
    let unit = text.chars().last()?;
    let scale = match unit {
        'm' => 1.0,
        'h' => 60.0,
        'd' => 1440.0,
        'w' => 10080.0,
        _ => return None,
    };
    let length = number(&text[..text.len() - unit.len_utf8()].into())?;
    quota_minutes(&(length * scale).into()).filter(|minutes| *minutes > 0)
}

struct Pool {
    id: String,
    label: String,
}

/// The first group with a measurement is the main pool; the others need distinct identifiers.
fn group_pool(group: &Object, index: usize, seen: &mut HashSet<String>) -> Pool {
    let name = nonblank(group.field("name"));
    let label = name.unwrap_or("Gemini").to_owned();
    if seen.is_empty() {
        seen.insert("main".into());
        return Pool { id: "main".into(), label };
    }
    let first_bucket = group.field("buckets").objects().map(|bucket| bucket.field("id")).find(|id| truthy(id));
    let by_bucket = slugify(strip(&first_bucket.map(text).unwrap_or_default()), "");
    let usable = |slug: &String| !slug.is_empty() && slug != "main";
    let base = name.map(|name| slugify(name, "")).filter(usable).or(Some(by_bucket).filter(usable));
    let base = base.unwrap_or_else(|| format!("group-{index}"));
    let numbered = (index..).map(|suffix| format!("{base}-{suffix}"));
    let id = [base.clone()].into_iter().chain(numbered).find(|id| !seen.contains(id)).unwrap_or_default();
    seen.insert(id.clone());
    Pool { id, label }
}

/// The group part of a `Group · window` label.
fn label_group(label: &str) -> &str {
    let group = label.split_once(" · ").map_or("", |(group, _)| strip(group));
    if group.is_empty() { "Gemini" } else { group }
}

fn pool_from_label(label: &str, item: &Object, primary_group: &str) -> Pool {
    let raw = item.field("pool");
    if truthy(raw.field("id")) && truthy(raw.field("label")) {
        return Pool { id: text(raw.field("id")), label: text(raw.field("label")) };
    }
    let group = label_group(label);
    let not_main = |slug: String| (slug != "main" && !slug.is_empty()).then_some(slug);
    let id = if !truthy(item.field("hidden_by_default")) && group == primary_group {
        "main".into()
    } else {
        let item_id = first_truthy([item.field("id")]).map(text).unwrap_or_default();
        not_main(slugify(group, "")).or_else(|| not_main(slugify(&item_id, "extra"))).unwrap_or_else(|| "extra".into())
    };
    Pool { id, label: group.to_owned() }
}

fn usage_data(payload: &Value) -> Option<&Object> {
    payload.field("command").field("data").as_object()
}

fn group_windows(group: &Object, index: usize, seen: &mut HashSet<String>) -> Vec<Object> {
    let mut pool = None;
    let mut windows: Vec<(Object, &Value)> = Vec::new();
    for bucket in group.field("buckets").objects() {
        let Some(fraction) = number(bucket.field("remaining_fraction")).filter(|f| (0.0..=1.0).contains(f)) else {
            continue;
        };
        let pool = pool.get_or_insert_with(|| group_pool(group, index, seen));
        let duration = bucket.field("window");
        let minutes = window_minutes(duration);
        let name = first_truthy([duration, bucket.field("name"), bucket.field("id")]).map_or("Quota".into(), text);
        let label = format!("{} · {name}", pool.label);
        let id = first_truthy([bucket.field("id")]).map_or_else(|| label.clone(), text);
        let duration_name = text(duration).to_lowercase();
        let is_session = duration.as_str().is_some() && duration_name == "5h";
        let mut window = Window {
            id: &id,
            label: &label,
            used: &((1.0 - fraction) * 100.0).into(),
            reset: bucket.field("reset_time"),
            minutes,
            kind: if is_session { "session" } else { kind_for(&label, minutes) },
            pool: Some((&pool.id, &pool.label)),
            hidden: false,
        }
        .build();
        if !matches!(minutes, Some(300 | 10080)) && !matches!(duration_name.as_str(), "weekly" | "session") {
            let raw = first_truthy([bucket.field("name"), bucket.field("id")]);
            if let Some(raw) = raw.filter(|raw| nonblank(raw).is_some()) {
                window.set("limit_label", raw);
            }
            window.set("limit_extra", true);
        }
        if pool.id != "main" {
            window.set("hidden_by_default", true);
        }
        windows.push((window, duration));
    }
    let ids: Vec<Value> = windows.iter().map(|(window, _)| window.field("id").clone()).collect();
    let identified = windows.into_iter().map(|(mut window, duration)| {
        let id = window.field("id").clone();
        if duration.as_str().is_some() && ids.iter().filter(|other| **other == id).count() > 1 {
            window.set("limit_identity", json::line(&vec![id, duration.clone()].into()));
        }
        window
    });
    identified.collect()
}

/// Quota windows and the plan from agy's raw usage response.
pub fn windows_from_usage(payload: &Value) -> (Vec<Object>, Option<String>) {
    let Some(data) = usage_data(payload) else { return (Vec::new(), None) };
    let mut seen = HashSet::new();
    let groups = data.field("groups").as_array().unwrap_or_default().iter().enumerate();
    let groups = groups.filter_map(|(index, group)| Some((index, group.as_object()?)));
    let windows = groups.flat_map(|(index, group)| group_windows(group, index, &mut seen)).collect();
    let plan = first_truthy([data.field("plan_tier"), data.field("plan")]).and_then(Value::as_str);
    (windows, plan.filter(|plan| is_encodable(plan)).map(str::to_owned))
}

fn banked_reset_meter(payload: &Value, captured_at: &str) -> Option<Object> {
    let data = usage_data(payload)?;
    let containers = [data].into_iter().chain(data.field("groups").objects());
    let lists: Vec<&Value> = containers
        .flat_map(|container| ["banked_resets", "bankedResets"].map(|key| container.field(key)))
        .filter(|value| value.as_array().is_some())
        .collect();
    if lists.is_empty() {
        return None;
    }
    let claimable = lists.iter().flat_map(|list| list.objects()).filter(|entry| entry.field("claimable").is_true());
    let expiries: Vec<String> = claimable
        .filter_map(|entry| {
            ["expires_at", "expiresAt", "expiration_time"].iter().map(|key| entry.field(key)).find(|v| !v.is_null())
        })
        .filter_map(timestamp)
        .filter(|expiry| expiry.as_str() > captured_at)
        .collect();
    let mut row = reset_credit_row(expiries.len(), "Gemini", captured_at);
    add_expiries(&mut row, expiries);
    Some(row)
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}

/// The name shown for a stored window.
fn item_label(item: &Object) -> String {
    first_truthy(["window", "label", "name", "id"].map(|key| item.field(key))).map_or("Quota".into(), text)
}

/// A window from a normalized hook record.
fn stored_window(item: &Object, primary_group: &str) -> Object {
    let label = item_label(item);
    let minutes = window_minutes(item.field("window")).or_else(|| match item.field("window_minutes") {
        value @ Value::Int(_) => quota_minutes(value).filter(|minutes| *minutes > 0),
        _ => None,
    });
    let used = number(item.either(&["used_percent", "usedPercent"])).or_else(|| {
        let remaining = number(item.field("remaining_fraction")).filter(|f| (0.0..=1.0).contains(f))?;
        Some((1.0 - remaining) * 100.0)
    });
    let kind = item.text("kind").filter(|kind| matches!(*kind, "session" | "weekly" | "model" | "other"));
    let pool = pool_from_label(&label, item, primary_group);
    let mut window = Window {
        id: &first_truthy([item.field("id"), item.field("name")]).map_or_else(|| label.clone(), text),
        label: &label,
        used: &used.filter(|used| (0.0..=100.0).contains(used)).into(),
        reset: item.either(&["resets_at", "reset_time"]),
        minutes,
        kind: kind.unwrap_or_else(|| kind_for(&label, minutes)),
        pool: Some((&pool.id, &pool.label)),
        hidden: false,
    }
    .build();
    for key in ["limit_label", "limit_identity"] {
        if nonblank(item.field(key)).is_some() {
            window.set(key, item.field(key));
        }
    }
    if item.field("limit_extra").is_true() {
        window.set("limit_extra", true);
    }
    // Keep visibility metadata when re-reading a normalized record.
    if truthy(item.field("hidden_by_default")) {
        window.set("hidden_by_default", true);
    }
    window
}

struct Stored {
    windows: Vec<Object>,
    plan: Option<String>,
    reset_meter: Option<Value>,
    source: &'static str,
}

fn normalized_record(data: &Object) -> io::Result<Stored> {
    let raw = data.field("windows");
    raw.as_array().ok_or_else(|| invalid("Expected a quota windows list"))?;
    let visible = raw.objects().find(|item| !truthy(item.field("hidden_by_default"))).or_else(|| raw.objects().next());
    let label = visible.map(item_label).unwrap_or_default();
    let primary_group = label_group(&label);
    let credits = data.field("limit_meters").as_array().unwrap_or_default().iter().find(|row| is_reset_credits(row));
    Ok(Stored {
        windows: raw.objects().map(|item| stored_window(item, primary_group)).collect(),
        plan: data.text("plan").map(str::to_owned),
        reset_meter: credits.cloned(),
        source: if data.text("source") == Some("agy-usage") { "agy-usage" } else { "agy-statusline" },
    })
}

/// Visible windows first, then session before weekly.
fn rank(window: &Object) -> (bool, u8) {
    let kind = match window.text("kind") {
        Some("session") => 0,
        Some("weekly") => 1,
        Some("model") => 2,
        _ => 3,
    };
    (truthy(window.field("hidden_by_default")), kind)
}

/// `None` when the snapshot is too old or from the future.
fn load_snapshot(meta: &Meta, path: &Path, include_expired: bool) -> io::Result<Option<Object>> {
    let mut file = open_regular(path)?;
    let modified = modified(&file.metadata()?);
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let payload = json::parse_bytes(bytes).map_err(|_| invalid("Expected JSON"))?;
    let data = payload.as_object().ok_or_else(|| invalid("Expected a quota snapshot object"))?;
    let use_captured = !truthy(data.field("checked_at")) && data.contains("captured_at");
    // Only a missing field falls back to the file time; a present but invalid value is rejected.
    let captured = data.get(if use_captured { "captured_at" } else { "checked_at" });
    let captured = captured.map_or_else(|| Stamp::from_epoch(modified), instant);
    let captured = captured.ok_or_else(|| invalid("Invalid quota snapshot timestamp"))?;
    let captured_at = captured.iso();
    let mut stored = if data.field("command").as_object().is_some() {
        let (windows, plan) = windows_from_usage(&payload);
        let reset_meter = banked_reset_meter(&payload, &captured_at).map(Value::Object);
        Stored { windows, plan, reset_meter, source: "agy-usage" }
    } else {
        normalized_record(data)?
    };
    if !stored.windows.iter().any(|window| has_reading(window) || !window.field("resets_at").is_null()) {
        return Err(invalid("No quota measurements in agy snapshot"));
    }
    stored.windows.sort_by_key(rank);
    let age = Stamp::now().since(captured);
    if age < 0.0 || (!include_expired && age > MAX_AGE) {
        return Ok(None);
    }
    let Stored { windows, plan, reset_meter, source } = stored;
    let record = Record { plan, state: "OK", source: Some(source), captured_at: Some(captured_at), windows, ..Record::default() };
    let mut record = record.build(meta);
    if let Some(row) = reset_meter {
        record.set("limit_meters", vec![row]);
    }
    let record = Value::Object(record);
    match record {
        Value::Object(record) if is_writable(&Value::Object(record.clone())) => Ok(Some(record)),
        _ => Err(invalid("Unwritable agy snapshot")),
    }
}

fn meta() -> &'static Meta {
    super::find("gemini").expect("gemini is registered")
}

pub fn read_snapshot(path: &Path, include_expired: bool) -> Option<Object> {
    load_snapshot(meta(), path, include_expired).ok().flatten()
}

/// Store a reading unless a newer one exists, keeping a known plan the new reading lacks.
pub fn write_snapshot(path: &Path, mut result: Object) -> io::Result<()> {
    let _lock = lock(path)?;
    // A stored plan can outlive the quota measurements.
    let previous = read_snapshot(path, true);
    let captured = timestamp(result.field("checked_at"));
    if let Some(previous) = &previous
        && captured.is_none_or(|captured| previous.text("captured_at").is_some_and(|stored| stored > captured.as_str()))
    {
        return Ok(());
    }
    if !nonblank(result.field("plan")).is_some_and(is_encodable) {
        let plan = previous.as_ref().map(|previous| previous.field("plan")).filter(|plan| nonblank(plan).is_some());
        result.set("plan", plan.cloned());
    }
    atomic_json(path, &result.into())
}

fn read_quota(meta: &Meta, previous: Option<&Object>) -> Object {
    if !detect() {
        return unavailable(meta, "NOT_INSTALLED", "agy not detected".to_owned());
    }
    match load_snapshot(meta, &snapshot_path(), false) {
        Ok(Some(record)) => return record,
        Err(error) if error.kind() == ErrorKind::InvalidData => {
            return failed_record(meta, previous, "SCHEMA_CHANGED", "Unreadable agy snapshot format", None);
        }
        // Missing and unreadable snapshots use the same fallback as expired snapshots.
        _ => {}
    }
    let has_windows = previous.is_some_and(|previous| truthy(previous.field("windows")));
    let state = if has_windows { "STALE" } else { "SOURCE_UNAVAILABLE" };
    failed_record(meta, previous, state, "No recent agy snapshot available", None)
}

pub fn read(meta: &Meta, previous: Option<&Object>) -> Object {
    let mut record = read_quota(meta, previous);
    let allowed = crate::config::load_or_default().provider(meta.id).is_some_and(|item| item.local_history);
    attach_history(&mut record, previous, allowed, gemini_history);
    record
}

/// The usage response, which can follow other output lines.
fn find_usage(stdout: &str) -> Option<Value> {
    let has_windows = |payload: &Value| !windows_from_usage(payload).0.is_empty();
    json::parse(stdout).ok().filter(has_windows).or_else(|| {
        let lines = stdout.rsplit('\n').filter(|line| line.trim_start().starts_with('{'));
        lines.filter_map(|line| json::parse(line).ok()).find(has_windows)
    })
}

/// Ask agy for its usage once; returns the process exit code.
pub fn refresh() -> i32 {
    let Some(program) = agy() else { return 1 };
    let mut command = Command::new(program);
    // An expired login must not open a browser window.
    command.args(["-p", "/usage", "--output-format", "json"]).env("BROWSER", "true");
    let output = match run(&mut command, Duration::from_secs(45)) {
        Ok(output) if output.code == 0 => output,
        Ok(output) => return output.code,
        Err(_) => return 1,
    };
    let checked_at = Stamp::now().iso();
    let Some(usage) = find_usage(&String::from_utf8_lossy(&output.stdout)) else { return 1 };
    let (windows, plan) = windows_from_usage(&usage);
    let mut result = obj! { "checked_at" => &checked_at, "plan" => plan, "windows" => windows, "source" => "agy-usage" };
    if let Some(row) = banked_reset_meter(&usage, &checked_at) {
        result.set("limit_meters", vec![row]);
    }
    i32::from(write_snapshot(&snapshot_path(), result).is_err())
}
