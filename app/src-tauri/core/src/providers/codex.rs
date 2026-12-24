//! Codex quota over the CLI's app-server protocol; no model requests.
use super::Meta;
use super::common::{error_state, failed_record, has_reading, kind_for};
use crate::codex_history::{codex_local_history, local_timezone_key};
use crate::json::{self, Object, Value};
use crate::limit_meters::{add_expiries, reset_credit_row, stale_reset_credits};
use crate::local_history::HISTORY_DAYS;
use crate::obj;
use crate::process::{Chunk, Output, stop, which};
use crate::schema::{Record, Window, timestamp, unavailable};
use crate::time::{Day, Stamp};
use crate::value::{
    first_truthy, has_valid_text, is_encodable, is_writable, nonblank, number, quota_minutes, slugify, small_count, text,
    title_case, truthy, uint64,
};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

const MAX_EXCHANGE_BYTES: usize = 8 * 1024 * 1024;
const REQUESTS: &str = r#"{"id": 1, "method": "initialize", "params": {"clientInfo": {"name": "quotacore", "version": "1"}}}
{"method": "initialized", "params": {}}
{"id": 2, "method": "account/rateLimits/read", "params": null}
{"id": 3, "method": "account/usage/read", "params": null}
"#;
const RATE_LIMITS: usize = 0;
const USAGE: usize = 1;
const MAIN_KEYS: [&str; 3] = ["primary", "secondary", "credits"];

pub fn executable() -> Option<PathBuf> {
    which("codex")
}

pub fn detect() -> bool {
    executable().is_some()
}

enum ExchangeError {
    /// The app-server answered the quota request with an error.
    Rejected(&'static str),
    Unavailable,
    Invalid,
}

/// Reads responses line by line and keeps the first valid answer to each request.
struct Responses {
    output: Output,
    pending: Vec<u8>,
    left: usize,
    answers: [Option<Value>; 2],
    malformed: bool,
    ended: bool,
}

impl Responses {
    fn accept(&mut self, line: &[u8]) {
        let Ok(message) = json::parse_bytes(line) else {
            self.malformed = true;
            return;
        };
        let Some(object) = message.as_object().filter(|object| !object.contains("method")) else { return };
        let slot = match object.field("id") {
            Value::Int(2) => RATE_LIMITS,
            Value::Int(3) => USAGE,
            _ => return,
        };
        if self.answers[slot].is_some() {
            return;
        }
        let body = object.either(&["error", "result"]);
        if body.as_object().is_none() {
            self.malformed = true;
        } else if has_valid_text(&message) {
            self.answers[slot] = Some(message);
        }
    }

    /// Read until the answer arrives, the output ends or the deadline passes.
    fn wait_for(&mut self, slot: usize, deadline: Instant) {
        let mut buffer = vec![0; 64 * 1024];
        while self.answers[slot].is_none() && !self.ended {
            let size = match self.output.read(&mut buffer, deadline) {
                Ok(Chunk::Data(size)) => size,
                Ok(Chunk::Timeout) => return,
                Ok(Chunk::End) | Err(_) => {
                    self.ended = true;
                    let rest = std::mem::take(&mut self.pending);
                    if !rest.is_empty() {
                        self.accept(&rest);
                    }
                    return;
                }
            };
            self.pending.extend_from_slice(&buffer[..size]);
            while let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
                let rest = self.pending.split_off(end + 1);
                let line = std::mem::replace(&mut self.pending, rest);
                self.left = self.left.saturating_sub(line.len());
                if self.left > 0 {
                    self.accept(&line);
                }
            }
            if self.pending.len() >= self.left {
                self.ended = true;
            }
        }
    }
}

fn talk(stdin: &mut ChildStdin, output: Output, timeout: Duration) -> Result<(Object, Value), ExchangeError> {
    let deadline = Instant::now() + timeout;
    stdin.write_all(REQUESTS.as_bytes()).map_err(|_| ExchangeError::Unavailable)?;
    let mut responses = Responses {
        output,
        pending: Vec::new(),
        left: MAX_EXCHANGE_BYTES,
        answers: [None, None],
        malformed: false,
        ended: false,
    };
    responses.wait_for(RATE_LIMITS, deadline);
    let Some(answer) = responses.answers[RATE_LIMITS].take() else {
        return Err(if responses.ended && responses.malformed { ExchangeError::Invalid } else { ExchangeError::Unavailable });
    };
    if let Some(error) = answer.as_object().and_then(|answer| answer.get("error")) {
        return Err(ExchangeError::Rejected(error_state(error.field("code"))));
    }
    // Account usage is optional, so it does not get the full time.
    responses.wait_for(USAGE, deadline.min(Instant::now() + Duration::from_secs(5)));
    let usage = responses.answers[USAGE].take().filter(|answer| answer.field("error").is_null());
    let usage = usage.map_or(Value::Null, |answer| answer.field("result").clone());
    Ok((answer.field("result").as_object().cloned().unwrap_or_default(), usage))
}

fn exchange() -> Result<(Object, Value), ExchangeError> {
    let program = executable().unwrap_or_else(|| "codex".into());
    let mut child = Command::new(program)
        .arg("app-server")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ExchangeError::Unavailable)?;
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let output = Output::new(child.stdout.take().expect("stdout is piped"));
    let result = talk(&mut stdin, output, Duration::from_secs(20));
    stop(&mut child);
    result
}

/// Token totals the account reports for each UTC day.
fn account_history(usage: &Value) -> Option<Object> {
    let usage = usage.as_object()?;
    let fields = [
        ("lifetime_tokens", "lifetimeTokens"),
        ("peak_daily_tokens", "peakDailyTokens"),
        ("current_streak_days", "currentStreakDays"),
        ("longest_streak_days", "longestStreakDays"),
    ];
    let summary: Object =
        fields.iter().map(|(key, source)| ((*key).to_owned(), uint64(usage.field("summary").field(source)).into())).collect();
    let today = Stamp::now().day();
    let mut daily: BTreeMap<Day, u64> = BTreeMap::new();
    for bucket in usage.field("dailyUsageBuckets").objects() {
        if let (Some(day), Some(tokens)) = (history_day(bucket.field("startDate")), uint64(bucket.field("tokens")))
            && day <= today
        {
            daily.insert(day, tokens);
        }
    }
    if daily.is_empty() && summary.values().all(Value::is_null) {
        return None;
    }
    let skipped = daily.len().saturating_sub(HISTORY_DAYS as usize);
    let daily = daily.into_iter().skip(skipped).map(|(day, tokens)| obj! { "date" => day.iso(), "tokens" => tokens });
    Some(obj! {
        "scope" => "account", "source" => "app-server", "unit" => "tokens",
        "summary" => summary, "daily" => daily.collect::<Vec<_>>(),
    })
}

/// Only the canonical date form is accepted, because rows are merged by their text.
fn history_day(value: &Value) -> Option<Day> {
    let text = value.as_str()?;
    Day::parse(text).filter(|day| day.iso() == text)
}

fn is_usage_bucket(row: &Value) -> bool {
    history_day(row.field("date")).is_some() && uint64(row.field("tokens")).is_some()
}

/// The session log summary, recomputed when the stored one is old or from another time zone.
fn local_history(now: Stamp, previous: &Object) -> Option<Object> {
    let local = previous.field("local");
    let is_fresh = || {
        let recorded = Stamp::parse(local.text("computed_at")?)?;
        let computed = recorded.local()?;
        let hourly = local.as_object()?.get("today_hourly")?;
        // Poll sooner until the first token event for today has been observed.
        let max_age = if hourly.is_null() { 300.0 } else { 1800.0 };
        let hours = |hours: &[Value]| hours.len() == 24 && hours.iter().all(|value| uint64(value).is_some());
        let fresh = local.text("timezone_key") == Some(&local_timezone_key())
            && Stamp::has_offset(local.text("computed_at")?)
            && recorded.same_offset(computed)
            && computed.day() == now.day()
            && (0.0..max_age).contains(&now.since(computed))
            && local.field("daily").as_array()?.iter().all(is_usage_bucket)
            && (hourly.is_null() || hours(hourly.as_array()?))
            && is_writable(local);
        Some(fresh)
    };
    if is_fresh() == Some(true) { local.as_object().cloned() } else { codex_local_history() }
}

/// Merge account totals with session logs. A log bucket fills a gap; it is never added to an account bucket.
fn attach_history(record: &mut Object, account: Option<&Object>, previous: &Object, allowed: bool) {
    let utc_now = Stamp::now();
    let now = utc_now.local().unwrap_or(utc_now);
    let local = allowed.then(|| local_history(now, previous)).flatten();
    if account.is_none() && local.is_none() {
        record.remove("history");
        return;
    }
    let mut history = obj! { "scope" => "local", "source" => "codex-session-logs", "unit" => "tokens" };
    if let Some(account) = account {
        // A cached account history can also contain an earlier local summary.
        history = obj! { "scope" => "account", "source" => "app-server", "unit" => "tokens" };
        for key in ["scope", "source", "unit"] {
            if let Some(value) = account.text(key).filter(|value| is_encodable(value)) {
                history.set(key, value);
            }
        }
        if let Value::Object(summary) = account.field("summary") {
            let counts = summary.iter().filter(|(key, _)| is_encodable(key));
            history.set("summary", counts.map(|(key, value)| (key.to_owned(), uint64(value).into())).collect::<Object>());
        }
    }
    let in_window = |today: Day| Day(today.0 - HISTORY_DAYS + 1)..=today;
    let mut daily: BTreeMap<Day, Object> = BTreeMap::new();
    if let Some(local) = &local {
        let rows = local.field("daily").objects().filter_map(|row| Some((history_day(row.field("date"))?, row.clone())));
        daily.extend(rows.filter(|(day, _)| in_window(now.day()).contains(day)));
    }
    let mut account_has_today = false;
    for value in account.map(|account| account.field("daily").as_array().unwrap_or_default()).unwrap_or_default() {
        let (Some(row), Some(day)) = (value.as_object(), history_day(value.field("date"))) else { continue };
        if !is_usage_bucket(value) || row.text("source") == Some("local") || !in_window(utc_now.day()).contains(&day) {
            continue;
        }
        account_has_today |= day == now.day();
        let kept = row.iter().filter(|(key, value)| is_encodable(key) && is_writable(value));
        daily.insert(day, kept.map(|(key, value)| (key.to_owned(), value.clone())).collect());
    }
    history.set("missing_days_unknown", true);
    history.set("daily", daily.into_values().collect::<Vec<_>>());
    if let Some(local) = local {
        let computed_at = local.field("computed_at").clone();
        let hourly = if account_has_today { Value::Null } else { local.field("today_hourly").clone() };
        history.set("local", local);
        history.set("computed_at", computed_at);
        history.set("today_hourly", hourly);
    }
    record.set("history", history);
}

fn used(entry: &Object) -> &Value {
    entry.either(&["usedPercent", "used_percent"])
}
fn reset(entry: &Object) -> &Value {
    entry.either(&["resetsAt", "resets_at"])
}
fn minutes(entry: &Object) -> Option<i128> {
    quota_minutes(entry.either(&["windowDurationMins", "window_duration_mins"]))
}

fn window_label(key: &str, entry: &Object, minutes: Option<i128>) -> String {
    match minutes {
        Some(300) => "5 hour".into(),
        Some(10080) => "7 day".into(),
        _ => title_case(&first_truthy([entry.field("name")]).map_or_else(|| key.to_owned(), text).replace('_', " ")),
    }
}

/// The provider's own name for a limit, untrimmed.
fn limit_label<'a>(key: &'a str, entry: &'a Object) -> &'a str {
    entry.text("name").filter(|name| !name.trim().is_empty()).unwrap_or(key)
}

fn main_window(key: &str, entry: &Object) -> Object {
    let minutes = minutes(entry);
    let label = window_label(key, entry, minutes);
    let is_main = MAIN_KEYS.contains(&key);
    let window = Window {
        id: key,
        label: if is_main { &label } else { "Extra window" },
        used: used(entry),
        reset: reset(entry),
        minutes,
        kind: kind_for(&label, minutes),
        pool: Some(("main", "Codex")),
        hidden: !is_main,
    }
    .build();
    if is_main { window } else { window.with("raw_label", label).with("limit_label", limit_label(key, entry)) }
}

/// Limits for individual models, each in its own pool.
fn pool_windows(limit_key: &str, group: &Object, main_id: &str) -> Vec<(Object, Option<String>)> {
    let name_of = |keys: [&str; 2]| first_truthy(keys.map(|key| group.field(key))).and_then(nonblank);
    let id = name_of(["limitId", "limit_id"]).unwrap_or(limit_key);
    if id == main_id || limit_key == main_id {
        return Vec::new();
    }
    let name = name_of(["limitName", "limit_name"]).unwrap_or(id);
    let not_main = |slug: String| (slug != "main").then_some(slug);
    let by_name = slugify(name, "extra");
    let pool = not_main(slugify(id, &by_name)).or_else(|| not_main(by_name)).unwrap_or_else(|| "extra".into());
    let mut windows = Vec::new();
    for (key, entry) in group.iter().filter(|(key, _)| *key != "credits") {
        let Some(entry) = entry.as_object() else { continue };
        let is_period = matches!(key, "primary" | "secondary");
        if number(used(entry)).is_none() && !(is_period && timestamp(reset(entry)).is_some()) {
            continue;
        }
        let minutes = minutes(entry);
        let suffix = window_label(key, entry, minutes);
        let mut window = Window {
            id: &format!("{id}-{key}"),
            label: &format!("{name} · {suffix}"),
            used: used(entry),
            reset: reset(entry),
            minutes,
            kind: kind_for(&suffix, minutes),
            pool: Some((&pool, name)),
            hidden: true,
        }
        .build();
        if !is_period {
            window.set("limit_label", limit_label(key, entry));
        }
        windows.push((window, (id != limit_key).then(|| limit_key.to_owned())));
    }
    windows
}

fn windows_from_response(payload: &Object) -> (Vec<Object>, Option<String>) {
    let empty = Object::new();
    let limits = first_truthy([payload.field("rateLimits"), payload.field("rate_limits")]);
    let limits = limits.and_then(Value::as_object).unwrap_or(&empty);
    let mut windows: Vec<Object> = limits
        .iter()
        .filter(|(key, _)| !matches!(*key, "planType" | "plan_type"))
        .filter_map(|(key, entry)| Some(main_window(key, entry.as_object()?)))
        .collect();
    let main_id = first_truthy([limits.field("limitId"), limits.field("limit_id")]).and_then(nonblank).unwrap_or("codex");
    let by_id = Some(payload.field("rateLimitsByLimitId")).filter(|v| !v.is_null());
    let by_id = by_id.unwrap_or(payload.field("rate_limits_by_limit_id")).as_object().unwrap_or(&empty);
    let groups = by_id.iter().filter_map(|(key, group)| Some((key, group.as_object()?)));
    let scoped: Vec<_> = groups.flat_map(|(key, group)| pool_windows(key, group, main_id)).collect();
    // Groups can report the same limit under different keys; the key then becomes part of the identity.
    let same =
        |a: &Object, b: &Object| a.field("id") == b.field("id") && a.field("pool").field("id") == b.field("pool").field("id");
    for (window, source) in &scoped {
        let repeated = scoped.iter().filter(|(other, _)| same(window, other)).count() > 1;
        let mut window = window.clone();
        if let Some(source) = source.as_ref().filter(|_| repeated) {
            window.set("limit_identity", json::line(&vec![window.field("id").clone(), source.into()].into()));
        }
        windows.push(window);
    }
    let plan = limits.either(&["planType", "plan_type"]).as_str().filter(|plan| is_encodable(plan));
    (windows, plan.map(str::to_owned))
}

fn reset_credit_meter(payload: &Object, captured_at: &str) -> Option<Object> {
    let summary = payload.either(&["rateLimitResetCredits", "rate_limit_reset_credits"]).as_object()?;
    let count = small_count(summary.either(&["availableCount", "available_count"]))?;
    let mut row = reset_credit_row(count, "Codex", captured_at);
    if count > 0 {
        let available = summary.field("credits").objects().filter(|credit| credit.text("status") == Some("available"));
        let expiries = available
            .map(|credit| credit.either(&["expiresAt", "expires_at"]))
            .filter(|expiry| matches!(expiry, Value::Int(_)))
            .filter_map(timestamp)
            .filter(|expiry| expiry.as_str() > captured_at);
        add_expiries(&mut row, expiries.collect());
    }
    Some(row)
}

fn measured_record(meta: &Meta, previous: Option<&Object>, payload: &Object) -> Object {
    let captured_at = Stamp::now().iso();
    let (windows, plan) = windows_from_response(payload);
    let measured =
        |window: &Object| has_reading(window) || (window.text("id") != Some("credits") && !window.field("resets_at").is_null());
    let credit = reset_credit_meter(payload, &captured_at);
    let source = Some("app-server");
    let mut record = if windows.iter().any(measured) {
        Record { plan, state: "OK", source, captured_at: Some(captured_at), windows, ..Record::default() }.build(meta)
    } else {
        failed_record(meta, previous, "SCHEMA_CHANGED", "No quota measurements in app-server response", source)
    };
    record.set("limit_meters", Vec::from_iter(credit));
    record
}

fn failure_record(meta: &Meta, previous: Option<&Object>, error: ExchangeError) -> Object {
    let fallback =
        if previous.is_some_and(|previous| truthy(previous.field("windows"))) { "STALE" } else { "SOURCE_UNAVAILABLE" };
    let (state, message) = match error {
        ExchangeError::Rejected("AUTH_REQUIRED") => ("AUTH_REQUIRED", "Codex app-server rejected credentials"),
        ExchangeError::Rejected("RATE_LIMITED") => ("RATE_LIMITED", "Codex app-server rate limited the request"),
        ExchangeError::Rejected(_) | ExchangeError::Unavailable => (fallback, "Codex app-server unavailable"),
        ExchangeError::Invalid => ("SCHEMA_CHANGED", "Codex app-server returned invalid data"),
    };
    let mut record = failed_record(meta, previous, state, message, Some("app-server"));
    if let Some(credit) = stale_reset_credits(previous) {
        record.set("limit_meters", vec![credit]);
    }
    record
}

pub fn read(meta: &Meta, previous: Option<&Object>) -> Object {
    if !detect() {
        return unavailable(meta, "NOT_INSTALLED", "Codex CLI not detected".to_owned());
    }
    let empty = Object::new();
    let history = previous.and_then(|previous| previous.field("history").as_object()).unwrap_or(&empty);
    let (mut record, account) = match exchange() {
        Ok((payload, usage)) => (measured_record(meta, previous, &payload), account_history(&usage)),
        Err(error) => (failure_record(meta, previous, error), None),
    };
    let account = account.or_else(|| (history.text("scope") == Some("account")).then(|| history.clone()));
    let allowed = crate::config::load_or_default().provider(meta.id).is_some_and(|item| item.local_history);
    attach_history(&mut record, account.as_ref(), history, allowed);
    record
}
