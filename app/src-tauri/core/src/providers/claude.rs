//! Claude Code usage: the live OAuth endpoint, then status line observations, then the local cache.
use super::Meta;
use super::common::{attach_history, error_state, first_text, has_reading, is_valid_token, kind_for, safe_error};
use crate::http::{self, Failure, Options, retry_after_seconds};
use crate::json::{self, Object, Value};
use crate::limit_meters::{add_expiries, is_reset_credits, reset_credit_row, stale_reset_credits};
use crate::obj;
use crate::paths::{atomic_json, data_path, env, read_json, read_marked_object, read_object, user_home};
use crate::process::{run, which};
use crate::schema::{Record, Window, instant, timestamp, unavailable};
use crate::time::{Stamp, epoch_now};
use crate::value::{
    general, is_encodable, is_writable, nonblank, number, plain_number, single_line, slugify, small_count, strip, title_case,
    truthy,
};
use crate::{config, local_history};
use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
const CLI_VERSION_FALLBACK: &str = "2.1.337";
const MAX_RESET_GRANTS: usize = 20;
const MAX_GRANT_LABEL: usize = 120;
pub const MAX_OBSERVATION_AGE: f64 = 45.0 * 60.0;
const MAX_RETRY_WAIT: i64 = 30 * 60;
const MAIN: Option<(&str, &str)> = Some(("main", "Claude"));
const MAIN_WINDOWS: [&str; 4] = ["five_hour", "fiveHour", "seven_day", "sevenDay"];

pub fn detect() -> bool {
    user_home().join(".claude").is_dir()
}

/// `x.y.z` as a separate word.
fn find_version(text: &str) -> Option<&str> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut previous = None;
    for (start, c) in text.char_indices() {
        if c.is_ascii_digit() && !previous.is_some_and(word) {
            let mut end = start;
            let mut parts = 0;
            loop {
                let digits = text[end..].bytes().take_while(u8::is_ascii_digit).count();
                if digits == 0 {
                    break;
                }
                end += digits;
                parts += 1;
                if parts == 3 || !text[end..].starts_with('.') {
                    break;
                }
                end += 1;
            }
            if parts == 3 && !text[end..].starts_with(word) {
                return Some(&text[start..end]);
            }
        }
        previous = Some(c);
    }
    None
}

/// The installed CLI version. A refresh can be a new process, so the answer is kept until the binary changes.
fn cli_version() -> String {
    let detected = || {
        let exe = which("claude")?;
        let store = data_path("claude-cli-version.json");
        let key = exe.canonicalize().ok().and_then(|target| {
            let info = target.metadata().ok()?;
            let modified = i128::from(info.mtime()) * 1_000_000_000 + i128::from(info.mtime_nsec());
            Some(Value::Array(vec![target.to_str()?.into(), modified.into()]))
        });
        if let (Some(key), Ok(saved)) = (&key, read_object(&store)) {
            let version = saved.text("version").filter(|version| find_version(version) == Some(version));
            if let Some(version) = version.filter(|_| saved.field("key") == key) {
                return Some(version.to_owned());
            }
        }
        let output = run(Command::new(exe).arg("--version"), Duration::from_secs(2)).ok().filter(|o| o.code == 0)?;
        let version = find_version(std::str::from_utf8(&output.stdout).ok()?)?.to_owned();
        if let Some(key) = key {
            let _ = atomic_json(&store, &obj! { "key" => key, "version" => &version }.into());
        }
        Some(version)
    };
    detected().unwrap_or_else(|| CLI_VERSION_FALLBACK.to_owned())
}

fn credentials() -> Object {
    read_marked_object(&user_home().join(".claude/.credentials.json"))
        .and_then(|data| data.field("claudeAiOauth").as_object().cloned())
        .unwrap_or_default()
}

/// Seconds left of the last `Retry-After`. The file carries it to the next collection.
fn retry_wait() -> Option<i64> {
    let saved = read_json(&data_path("claude-retry.json")).ok()?;
    let wait = (number(saved.field("until"))? - epoch_now()).trunc();
    // A longer wait means the clock moved back.
    (wait > 0.0 && wait <= MAX_RETRY_WAIT as f64).then_some(wait as i64)
}

fn is_expired(expiry: &Value) -> bool {
    let now = epoch_now() * 1000.0;
    match expiry {
        Value::Str(_) => number(expiry).is_some_and(|expiry| expiry < now),
        Value::Int(i) => (*i as f64) < now,
        Value::Big(digits) => digits.starts_with('-'),
        Value::Float(f) => *f < now,
        _ => false,
    }
}

struct LiveError {
    state: &'static str,
    message: String,
}

fn live(auth: &Object, reset_grants: bool) -> Result<Object, LiveError> {
    let fail = |state, message: &str| LiveError { state, message: message.to_owned() };
    let token = auth.text("accessToken").filter(|token| is_valid_token(token) && !is_expired(auth.field("expiresAt")));
    let Some(token) = token else {
        return Err(fail("AUTH_REQUIRED", "Claude credentials unavailable or expired"));
    };
    if let Some(wait) = retry_wait() {
        return Err(fail("RATE_LIMITED", &format!("Usage endpoint rate limited the request; retry after {wait} seconds")));
    }
    // The undocumented reset-grants block requires the CLI query params and User-Agent.
    let (url, agent) = if reset_grants {
        (format!("{USAGE_URL}?at_wall=1&skip_spend=1"), format!("claude-cli/{} (external, cli)", cli_version()))
    } else {
        (USAGE_URL.to_owned(), "quotacore/0.1".to_owned())
    };
    let bearer = format!("Bearer {token}");
    let headers = [("Authorization", bearer.as_str()), ("anthropic-beta", "oauth-2025-04-20"), ("User-Agent", &agent)];
    let options = Options { headers: &headers, timeout: Duration::from_secs(15), proxy: true };
    match http::get(&url, &options) {
        Ok(body) => match json::parse_bytes(&body) {
            Ok(Value::Object(usage)) => Ok(usage),
            _ => Err(fail("SCHEMA_CHANGED", "Invalid usage response")),
        },
        Err(Failure::Status { code, retry_after }) => match error_state(&i64::from(code).into()) {
            "AUTH_REQUIRED" => Err(fail("AUTH_REQUIRED", "Usage endpoint rejected credentials")),
            "RATE_LIMITED" => {
                let mut detail = "Usage endpoint rate limited the request".to_owned();
                if let Some(seconds) = retry_after_seconds(retry_after.as_deref()) {
                    let until = epoch_now() + seconds.min(MAX_RETRY_WAIT) as f64;
                    let _ = atomic_json(&data_path("claude-retry.json"), &obj! { "until" => until }.into());
                    detail += &format!("; retry after {} seconds", general(seconds as f64));
                }
                Err(fail("RATE_LIMITED", &detail))
            }
            state => Err(fail(state, &format!("Usage endpoint returned HTTP {code}"))),
        },
        Err(_) => Err(fail("SOURCE_UNAVAILABLE", "Usage endpoint unavailable")),
    }
}

struct Grant {
    record: Object,
    left: i128,
    ends: Stamp,
    paused: bool,
}

fn grant(entry: &Object) -> Option<Grant> {
    let label: String = single_line(entry.field("label")).chars().take(MAX_GRANT_LABEL).collect();
    let label = strip(&label);
    let left = small_count(entry.field("resets_left"))?;
    let total = small_count(entry.field("resets_total"))?;
    let ends = entry.text("ends_at").and_then(|text| instant(&text.into()))?;
    let flag = |key| match entry.get(key) {
        None => Some(false),
        Some(Value::Bool(value)) => Some(*value),
        Some(_) => None,
    };
    let (paused, usable_now) = (flag("paused")?, flag("usable_now")?);
    if label.is_empty() || !is_encodable(label) {
        return None;
    }
    let record = obj! {
        "label" => label, "left" => left, "total" => total, "ends_at" => ends.iso(),
        "paused" => paused, "usable_now" => usable_now,
    };
    Some(Grant { record, left, ends, paused })
}

/// The reset credits meter from the optional grant block of a usage response.
fn reset_grant_meter(usage: &Object, captured: Stamp) -> Option<Object> {
    let block = usage.field("cedar_ember");
    if !block.field("eligible").is_true() {
        return None;
    }
    block.field("grants").as_array()?;
    let grants: Vec<Grant> = block.field("grants").objects().filter_map(grant).take(MAX_RESET_GRANTS).collect();
    let usable = || grants.iter().filter(|grant| !grant.paused && grant.ends > captured);
    let remaining = small_count(&usable().map(|grant| grant.left).sum::<i128>().into())?;
    let expiries = usable().filter(|grant| grant.left > 0).map(|grant| grant.ends.iso()).collect();
    let mut row = reset_credit_row(remaining, "Claude", &captured.iso());
    row.set("grants", grants.into_iter().map(|grant| grant.record).collect::<Vec<_>>());
    add_expiries(&mut row, expiries);
    Some(row)
}

fn scope_name(scope: &Value) -> Option<&str> {
    const NAMES: [&str; 3] = ["display_name", "name", "id"];
    fn named(value: &Value) -> Option<&str> {
        match value {
            Value::Object(fields) => first_text(fields, &NAMES),
            other => nonblank(other),
        }
    }
    let Value::Object(fields) = scope else { return nonblank(scope) };
    named(fields.field("model"))
        .or_else(|| named(fields.field("surface")))
        .or_else(|| first_text(fields, &NAMES))
        .or_else(|| fields.values().find_map(named))
}

/// Which period a scoped limit covers and which model or surface it is for.
type Scope = (&'static str, String);

#[derive(Default)]
struct Limits {
    session: Option<Object>,
    weekly: Option<Object>,
    scoped: Vec<Object>,
    covered: HashSet<Scope>,
}

fn main_window(id: &str, used: &Value, reset: &Value) -> Object {
    let weekly = matches!(id, "seven_day" | "sevenDay" | "seven");
    let (label, minutes, kind) = if weekly { ("7 day", 10080, "weekly") } else { ("5 hour", 300, "session") };
    Window { id, label, used, reset, minutes: Some(minutes), kind, pool: MAIN, hidden: false }.build()
}

fn kind_slug(kind: &str) -> String {
    let mut out = String::new();
    for c in kind.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let slug = out.trim_matches(['-', '_']);
    if slug.is_empty() { "limit".into() } else { slug.into() }
}

/// The window for one scoped limit and the source fields that identify it.
fn scoped_window(entry: &Object, kind: &str, used: &Value) -> Option<(Object, Vec<Value>, Option<Scope>)> {
    let group = strip(entry.text("group").unwrap_or_default()).to_lowercase();
    let period = match group.as_str() {
        "session" => Some(("session", 300)),
        "weekly" => Some(("weekly", 10080)),
        _ => None,
    };
    let human = if kind.is_empty() { "limit" } else { kind }.replace('_', " ");
    let human = strip(&human);
    let scope = scope_name(entry.field("scope"));
    let kind_scope = slugify(kind, "extra");
    let (name, slug) = match scope {
        Some(scope) => (scope.to_owned(), slugify(scope, &kind_scope)),
        None => (Some(title_case(human)).filter(|name| !name.is_empty()).unwrap_or_else(|| "Extra".into()), kind_scope),
    };
    let label = match period {
        Some((period, _)) => format!("{name} · {period}"),
        None if scope.is_some() => format!("{name} · {}", human.to_lowercase()),
        None => name.clone(),
    };
    if !is_encodable(&label) {
        return None;
    }
    let minutes = period.map(|(_, minutes)| minutes);
    let mut window = Window {
        id: &format!("limit-{}-{slug}", kind_slug(if kind.is_empty() { "limit" } else { kind })),
        label: &label,
        used,
        reset: entry.field("resets_at"),
        minutes,
        kind: kind_for(&label, minutes),
        pool: Some((&slug, &name)),
        hidden: true,
    }
    .build();
    let is_plain_scope = matches!(kind, "weekly_scoped" | "session_scoped" | "session_surface");
    if !kind.is_empty() && (scope.is_none() || !is_plain_scope) {
        window.set("limit_label", kind);
    }
    let covers = period.filter(|_| has_reading(&window)).map(|(period, _)| (period, slug));
    Some((window, vec![kind.into(), group.into(), scope.unwrap_or(kind).into()], covers))
}

fn parse_limits(raw: &Value) -> Limits {
    let mut limits = Limits::default();
    let mut sources: Vec<Vec<Value>> = Vec::new();
    for entry in raw.objects() {
        let kind = nonblank(entry.field("kind")).unwrap_or_default();
        let used = entry.either(&["percent", "utilization", "used_percentage"]);
        let main = match kind {
            "session" => Some((&mut limits.session, "five_hour")),
            "weekly_all" => Some((&mut limits.weekly, "seven_day")),
            _ => None,
        };
        if let Some((slot, id)) = main {
            if !slot.as_ref().is_some_and(has_reading) {
                *slot = Some(main_window(id, used, entry.field("resets_at")));
            }
            continue;
        }
        if kind.is_empty() && number(used).is_none() {
            continue;
        }
        if let Some((window, source, covers)) = scoped_window(entry, kind, used) {
            limits.covered.extend(covers);
            limits.scoped.push(window);
            sources.push(source);
        }
    }
    // Different limits can share an identifier; their source fields tell them apart.
    let ids: Vec<Value> = limits.scoped.iter().map(|window| window.field("id").clone()).collect();
    for (index, window) in limits.scoped.iter_mut().enumerate() {
        if (0..ids.len()).any(|other| ids[other] == ids[index] && sources[other] != sources[index]) {
            let mut identity = vec![ids[index].clone()];
            identity.extend(sources[index].iter().cloned());
            window.set("limit_identity", json::line(&Value::Array(identity)));
        }
    }
    limits
}

/// A per-model window from the older `seven_day_<model>` fields.
fn legacy_scope(key: &str, used: &Value) -> Option<(&'static str, i128, String, String)> {
    let (suffix, period, minutes) = match key.strip_prefix("seven_day_") {
        Some(suffix) => (suffix, "weekly", 10080),
        None => (key.strip_prefix("five_hour_")?, "session", 300),
    };
    if suffix.is_empty() || number(used).is_none() {
        return None;
    }
    Some((period, minutes, slugify(suffix, "extra"), title_case(strip(&suffix.replace('_', " ")))))
}

fn usage_windows(data: &Object) -> Vec<Object> {
    let limits = parse_limits(data.field("limits"));
    let mut windows = Vec::new();
    let mut legacy: HashSet<Scope> = HashSet::new();
    let (mut has_session, mut has_weekly) = (false, false);
    for (key, entry) in data.iter() {
        let Some(entry) = entry.as_object() else { continue };
        if matches!(key, "cedar_ember" | "juniper_tide") || !is_encodable(key) {
            continue;
        }
        let used = entry.either(&["utilization", "used_percentage"]);
        let reset = entry.field("resets_at");
        if MAIN_WINDOWS.contains(&key) {
            let mut window = main_window(key, used, reset);
            let weekly = key.starts_with("seven");
            let fallback = if weekly { &limits.weekly } else { &limits.session };
            if let Some(fallback) = fallback.as_ref().filter(|fallback| !has_reading(&window) && has_reading(fallback)) {
                window = fallback.clone().with("id", key);
            }
            windows.push(window);
            *(if weekly { &mut has_weekly } else { &mut has_session }) = true;
        } else if let Some((period, minutes, slug, name)) = legacy_scope(key, used) {
            let scope = (period, slug);
            if limits.covered.contains(&scope) {
                continue;
            }
            let window = Window {
                id: key,
                label: &format!("{name} · {period}"),
                used,
                reset,
                minutes: Some(minutes),
                kind: period,
                pool: Some((&scope.1, &name)),
                hidden: true,
            }
            .build();
            if has_reading(&window) {
                legacy.insert(scope);
            }
            windows.push(window);
        } else {
            let window =
                Window { id: key, label: "Extra window", used, reset, minutes: None, kind: "other", pool: MAIN, hidden: true };
            let raw_label = title_case(&key.replace('_', " "));
            windows.push(window.build().with("raw_label", raw_label).with("limit_label", key));
        }
    }
    let scoped = limits.scoped.into_iter().filter(|window| {
        let kind = window.text("kind").unwrap_or_default();
        let pool = window.field("pool").text("id").unwrap_or_default();
        has_reading(window) || !legacy.iter().any(|(period, slug)| *period == kind && slug == pool)
    });
    let main = limits.session.filter(|_| !has_session).into_iter().chain(limits.weekly.filter(|_| !has_weekly));
    main.chain(windows).chain(scoped).collect()
}

struct Reading {
    windows: Vec<Object>,
    captured_at: Option<String>,
}

fn is_recent(age: f64) -> bool {
    (0.0..=MAX_OBSERVATION_AGE).contains(&age)
}

/// The last quota the status line hook saved.
fn read_observation() -> Option<Reading> {
    let paths = env("QUOTACORE_CLAUDE_OBSERVATION").map(PathBuf::from).into_iter();
    paths.chain([data_path("claude-observation.json")]).find_map(|path| {
        let data = read_object(&path).ok()?;
        let epoch = number(data.field("epoch")).filter(|epoch| is_recent(epoch_now() - epoch))?;
        let windows: Vec<Object> = ["five", "seven"]
            .into_iter()
            .filter(|key| plain_number(data.field(key)).is_some_and(|used| (0.0..=100.0).contains(&used)))
            .map(|key| main_window(key, data.field(key), data.field(&format!("{key}_reset"))))
            .collect();
        (!windows.is_empty()).then(|| Reading { windows, captured_at: timestamp(&epoch.into()) })
    })
}

/// The status line reports only the main windows, so keep unexpired model windows from the last record.
fn carry_scoped_windows(windows: &mut Vec<Object>, previous: Option<&Object>) {
    let Some(previous) = previous else { return };
    let now = Stamp::now();
    let captured = previous.text("captured_at").filter(|text| timestamp(&(*text).into()).is_some());
    let seen: Vec<Value> = windows.iter().map(|window| window.field("id").clone()).collect();
    for window in previous.field("windows").objects() {
        let Some(id) = window.text("id").filter(|id| !strip(id).is_empty() && !seen.iter().any(|s| s.as_str() == Some(id)))
        else {
            continue;
        };
        let pool = window.field("pool").field("id");
        let scoped = (truthy(pool) && pool.as_str() != Some("main")) || id.starts_with("limit-");
        if !scoped || !instant(window.field("resets_at")).is_some_and(|reset| reset > now) {
            continue;
        }
        let mut item = window.clone().with("stale", true);
        if let Some(captured) = captured.filter(|_| !item.contains("captured_at")) {
            item.set("captured_at", captured);
        }
        let item = Value::Object(item);
        if is_writable(&item) {
            windows.extend(item.as_object().cloned());
        }
    }
}

/// The usage Claude Code cached for its own display.
fn read_cache() -> Option<Reading> {
    let data = read_object(&user_home().join(".claude.json")).ok()?;
    let cached = data.field("cachedUsageUtilization");
    let captured = Stamp::from_epoch(plain_number(cached.field("fetchedAtMs"))? / 1000.0)?;
    if !is_recent(Stamp::now().epoch() - captured.epoch()) {
        return None;
    }
    let windows = usage_windows(cached.field("utilization").as_object()?);
    windows.iter().any(has_reading).then(|| Reading { windows, captured_at: Some(captured.iso()) })
}

/// Reset credits survive a failed live request; without the permission they are removed.
fn carry_reset_meter(record: &mut Object, fresh: Option<Object>, previous: Option<&Object>, allowed: bool) {
    if allowed {
        if let Some(credit) = fresh.or_else(|| stale_reset_credits(previous)) {
            record.set("limit_meters", vec![credit]);
        }
    } else if let Some(rows) = record.field("limit_meters").as_array() {
        let kept: Vec<Value> = rows.iter().filter(|row| !is_reset_credits(row)).cloned().collect();
        if kept.is_empty() {
            record.remove("limit_meters");
        } else {
            record.set("limit_meters", kept);
        }
    }
}

fn read_quota(meta: &Meta, previous: Option<&Object>, reset_grants: bool) -> Object {
    let auth = credentials();
    let plan = auth.text("subscriptionType").filter(|plan| is_encodable(plan)).map(str::to_owned);
    let mut fresh_credit = None;
    let failure = match live(&auth, reset_grants) {
        Ok(usage) => {
            let captured = Stamp::now();
            let windows = usage_windows(&usage);
            fresh_credit = reset_grants.then(|| reset_grant_meter(&usage, captured)).flatten();
            if windows.iter().any(has_reading) {
                let captured_at = Some(captured.iso());
                let record = Record { plan, state: "OK", source: Some("oauth-usage"), captured_at, windows, ..Record::default() };
                let mut record = record.build(meta);
                if reset_grants {
                    record.set("limit_meters", Vec::from_iter(fresh_credit));
                }
                return record;
            }
            let message = "Usage response contained no recognized quota windows".to_owned();
            LiveError { state: "SCHEMA_CHANGED", message }
        }
        Err(failure) => failure,
    };
    // Sign-in and rate limit problems stay visible even while older numbers are shown.
    let stale_state = if matches!(failure.state, "AUTH_REQUIRED" | "RATE_LIMITED") { failure.state } else { "STALE" };
    let error = safe_error(&failure.message);
    let mut record = if let Some(mut reading) = read_observation() {
        carry_scoped_windows(&mut reading.windows, previous);
        let Reading { windows, captured_at } = reading;
        Record { plan, state: "OK", source: Some("statusline"), captured_at, windows, ..Record::default() }.build(meta)
    } else if let Some(Reading { windows, captured_at }) = read_cache() {
        let source = Some("cache");
        Record { plan, state: stale_state, source, captured_at, stale: true, error, windows, meters: Vec::new() }.build(meta)
    } else if let Some(previous) = previous.filter(|previous| truthy(previous.field("windows"))) {
        previous.clone().with("state", stale_state).with("stale", true).with("error", error)
    } else {
        Record { plan, state: failure.state, error, ..Record::default() }.build(meta)
    };
    carry_reset_meter(&mut record, fresh_credit, previous, reset_grants);
    record
}

pub fn read(meta: &Meta, previous: Option<&Object>) -> Object {
    let config = config::load_or_default();
    let settings = config.provider(meta.id);
    let mut record = if detect() {
        read_quota(meta, previous, settings.is_some_and(|item| item.reset_grants))
    } else {
        unavailable(meta, "NOT_INSTALLED", "Claude Code not detected".to_owned())
    };
    let allowed = settings.is_some_and(|item| item.local_history);
    attach_history(&mut record, previous, allowed, local_history::claude_history);
    record
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_versions_as_words() {
        assert_eq!(find_version("2.1.337 (Claude Code)"), Some("2.1.337"));
        assert_eq!(find_version("build 10 v2 2.1 3.4.5"), Some("3.4.5"));
        assert_eq!(find_version("v2.1.3"), None);
        assert_eq!(find_version("2.1.3a"), None);
    }

    #[test]
    fn separates_limits_that_share_an_identifier() {
        let raw = json::parse(
            r#"[{"kind":"weekly_scoped","group":"weekly","percent":10,"scope":{"model":"A b"}},
                {"kind":"weekly_scoped","group":"weekly","percent":20,"scope":{"model":"a-b"}}]"#,
        );
        let limits = parse_limits(&raw.unwrap());
        assert_eq!(
            limits.scoped[0].text("limit_identity"),
            Some(r#"["limit-weekly_scoped-a-b", "weekly_scoped", "weekly", "A b"]"#)
        );
    }
}
