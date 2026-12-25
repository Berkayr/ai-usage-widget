//! Compares usage with the elapsed share of each quota period.
use crate::forecast::{calculate_forecast, window_length};
use crate::json::{self, Object, Value};
use crate::obj;
use crate::paths::{atomic_json, atomic_write, data_path, lock, read_object};
use crate::quota_history::Sample;
use crate::samples::{date, read_samples};
use crate::time::{Stamp, epoch_now};
use crate::value::{first_truthy, number, round_to, text, truthy};
use std::fmt::Write;
use std::io;
use std::path::Path;

const MAX_LOG_BYTES: usize = 1024 * 1024;
const MAX_LOG_AGE: f64 = 30.0 * 86400.0;
/// Providers report the same reset a little differently each time.
const RESET_JITTER: f64 = 60.0;

#[derive(Default)]
pub struct Options {
    ceilings: Object,
    previous_profiles: Object,
    max_age_minutes: f64,
}

fn age_minutes(provider: &Object, now: Stamp) -> Option<f64> {
    let stamps = ["captured_at", "last_success_at"].iter().filter_map(|key| date(provider.field(key)));
    stamps.into_iter().find(|stamp| *stamp <= now).map(|stamp| now.since(stamp) / 60.0)
}

/// The numbers a profile is chosen from.
struct Reading {
    minutes: i64,
    used: f64,
    elapsed: f64,
    gap: f64,
    ceiling: f64,
}

fn ceiling_for(provider: &str, ceilings: &Object) -> f64 {
    number(ceilings.field(provider)).unwrap_or(if provider == "gemini" { 100.0 } else { 90.0 })
}

/// A window with its pace, or with status `unknown` when its period is not known.
fn pace_window(source: &Object, forecast: Option<Object>, ceiling: f64, now: Stamp) -> Option<(Object, Option<Reading>)> {
    let mut used = number(source.field("used_percent"))?.clamp(0.0, 100.0);
    let mut reset = date(source.field("resets_at"))?;
    let mut length = window_length(source);
    let rolled = reset <= now;
    if let Some(minutes) = length.filter(|_| rolled) {
        match reset.roll_past(now, minutes) {
            Some(next) => (reset, used) = (next, 0.0),
            None => length = None,
        }
    }
    let mut row = obj! {
        "id" => source.field("id"), "label" => source.field("label"), "kind" => source.field("kind"),
        "used" => used, "resets_at" => reset.iso(),
    };
    if let Some(forecast) = forecast {
        row.set("forecast", forecast);
    }
    let Some(minutes) = length else { return Some((row.with("status", "unknown"), None)) };
    let left = reset.since(now).max(0.0);
    let elapsed = (1.0 - left / 60.0 / minutes as f64).clamp(0.0, 1.0);
    let expected = ceiling * elapsed;
    let projected = (used / elapsed.max(0.05)).min(100.0);
    row.set("status", "known");
    row.set("window_minutes", minutes);
    if rolled {
        row.set("rolled", true);
    }
    let reading =
        Reading { minutes, used: round_to(used, 2), elapsed: round_to(elapsed, 4), gap: round_to(expected - used, 2), ceiling };
    row.set("used", reading.used);
    row.set("elapsed", reading.elapsed);
    row.set("gap", reading.gap);
    row.set("hours_left", round_to(left / 3600.0, 2));
    row.set("projected_unused", round_to((ceiling - projected).max(0.0), 2));
    row.set("ceiling", ceiling);
    Some((row, Some(reading)))
}

fn choose_profile(readings: &[Reading], previous: Option<&str>) -> &'static str {
    let short_is_full = readings.iter().any(|r| r.minutes <= 300 && r.used >= 85.0);
    let weekly = |test: fn(&Reading) -> bool| readings.iter().any(|r| r.minutes >= 10000 && test(r));
    if readings.is_empty() {
        "UNKNOWN"
    } else if short_is_full || weekly(|r| r.gap <= -10.0) {
        "SAVE"
    } else if weekly(|r| r.elapsed >= 0.85 && r.ceiling - r.used >= 10.0) {
        "LAST_CALL"
    } else if weekly(|r| r.gap >= 15.0) || (previous == Some("SPARE") && weekly(|r| r.gap >= 5.0)) {
        "SPARE"
    } else {
        "NORMAL"
    }
}

fn pace_provider(provider: &Object, now: Stamp, options: &Options, samples: Option<&[Sample]>) -> Option<Object> {
    let sources = provider.field("windows").as_array()?;
    let id = provider.get("id").map_or_else(|| "unknown".to_owned(), text);
    let state = provider.text("state");
    let stale = truthy(provider.field("stale")) || truthy(provider.field("error")) || state != Some("OK");
    let unusable = matches!(state, None | Some("AUTH_REQUIRED" | "NO_SUBSCRIPTION" | "DISABLED" | "NOT_INSTALLED"));
    let age = age_minutes(provider, now).filter(|age| stale && !unusable && *age <= options.max_age_minutes);
    let ceiling = ceiling_for(&id, &options.ceilings);
    let visible = sources.iter().filter_map(Value::as_object).filter(|source| !truthy(source.field("hidden_by_default")));
    let (windows, readings): (Vec<Object>, Vec<Option<Reading>>) = visible
        .filter_map(|source| {
            let forecast = samples.and_then(|samples| calculate_forecast(provider, source, now, samples));
            pace_window(source, forecast, ceiling, now)
        })
        .unzip();
    if windows.is_empty() {
        return None;
    }
    let readings: Vec<Reading> = readings.into_iter().flatten().collect();
    let is_usable = !unusable && (!stale || age.is_some());
    let previous = options.previous_profiles.text(&id);
    let profile = if is_usable { choose_profile(&readings, previous) } else { "UNKNOWN" };
    let label = provider.get("label").cloned().unwrap_or_else(|| id.clone().into());
    let mut item = obj! { "id" => id, "label" => label, "profile" => profile, "windows" => windows };
    if let Some(age) = age {
        item.set("stale", true);
        item.set("age_minutes", round_to(age, 2));
    }
    Some(item)
}

/// Build a pacing report from a snapshot; pure apart from its arguments.
pub fn calculate_pace(snapshot: &Value, now: Stamp, options: &Options, samples: Option<&[Sample]>) -> Object {
    let providers = snapshot.field("providers").objects().filter_map(|p| pace_provider(p, now, options, samples));
    obj! { "generated_at" => now.utc().iso(), "providers" => providers.collect::<Vec<_>>() }
}

fn windows_of(report: &Value) -> impl Iterator<Item = ((&str, &str), &Object)> {
    report.field("providers").objects().flat_map(|provider| {
        let id = provider.text("id");
        let windows = provider.field("windows").objects();
        windows.filter_map(move |window| Some(((id?, window.text("id")?), window)))
    })
}

/// Reset times that moved forward since the previous run.
fn reset_events(current: &Value, previous: &Value) -> Vec<Object> {
    let mut events = Vec::new();
    for (key, window) in windows_of(current) {
        let Some((_, prior)) = windows_of(previous).filter(|(other, _)| *other == key).last() else { continue };
        let resets = date(prior.field("resets_at")).zip(date(window.field("resets_at")));
        let amount = |field, missing: f64| prior.get(field).map_or(Some(missing), number);
        let unused = amount("ceiling", 90.0).zip(amount("used", 0.0)).map(|(ceiling, used)| ceiling - used);
        if let Some(unused) =
            unused.filter(|unused| unused.is_finite() && resets.is_some_and(|(old, new)| new.since(old) > RESET_JITTER))
        {
            events.push(obj! {
                "event" => "reset", "provider" => key.0, "window" => key.1, "last_used_percent" => prior.field("used"),
                "unused" => round_to(unused, 2), "resets_at" => prior.field("resets_at"),
            });
        }
    }
    events
}

/// Lines of the log that are recent and readable. An oversize old file is discarded, not read.
fn recent_lines(path: &Path) -> io::Result<Vec<String>> {
    match path.metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
        Ok(info) if info.len() > MAX_LOG_BYTES as u64 => return Ok(Vec::new()),
        Ok(_) => {}
    }
    let bytes = std::fs::read(path)?;
    let oldest = epoch_now() - MAX_LOG_AGE;
    let is_recent = |line: &&str| {
        let Ok(row) = json::parse(line) else { return false };
        let stamp = first_truthy(["generated_at", "at", "timestamp"].map(|key| row.field(key)));
        stamp.and_then(date).is_some_and(|stamp| stamp.epoch() >= oldest)
    };
    let lines = bytes.split(|b| matches!(b, b'\n' | b'\r')).filter_map(|line| std::str::from_utf8(line).ok());
    Ok(lines.filter(is_recent).map(str::to_owned).collect())
}

/// Append to a bounded private log: at most 1 MiB and 30 days.
fn append_log(path: &Path, records: Vec<Object>) -> io::Result<()> {
    let _lock = lock(path)?;
    let mut lines = recent_lines(path)?;
    let seconds = Stamp::from_epoch(epoch_now().floor()).unwrap_or_else(Stamp::now).iso();
    let stamp = seconds.replace("+00:00", "Z");
    for record in records {
        let mut row = obj! { "generated_at" => &stamp };
        record.iter().for_each(|(key, value)| row.set(key, value));
        lines.push(json::compact(&row.into(), false));
    }
    let mut size = 0;
    let kept = lines.iter().rev().filter(|line| !line.contains(json::LONE_SURROGATE) && line.len() < MAX_LOG_BYTES);
    let kept = kept.take_while(|line| {
        size += line.len() + 1;
        size <= MAX_LOG_BYTES
    });
    let mut kept: Vec<&str> = kept.map(String::as_str).collect();
    kept.reverse();
    let content = kept.iter().fold(String::new(), |text, line| text + line + "\n");
    atomic_write(path, content.as_bytes())
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Json,
    Line,
    Table,
}

fn max_age(options: &Object) -> f64 {
    match options.get("max_age_minutes") {
        Some(Value::Bool(value)) => f64::from(*value),
        Some(value) => number(value).unwrap_or(30.0),
        None => 30.0,
    }
    .max(0.0)
}

/// Compute the report and record it; `log` also appends to the history.
pub fn run(snapshot: &Value, mode: Mode, log: bool, persist: bool) -> io::Result<Object> {
    let object = |value: &Value| value.as_object().cloned().unwrap_or_default();
    let settings = read_object(&data_path("pace.json")).unwrap_or_default();
    let state_path = data_path("pace-state.json");
    let state = read_object(&state_path).unwrap_or_default();
    let options = Options {
        ceilings: object(settings.field("ceilings")),
        previous_profiles: object(state.field("profiles")),
        max_age_minutes: max_age(&settings),
    };
    let now = Stamp::now();
    let samples = if mode == Mode::Json { read_samples(now) } else { None };
    let report = calculate_pace(snapshot, now, &options, samples.as_deref());
    if persist {
        let value = Value::from(report.clone());
        let last = if log {
            let run = report.iter().fold(obj! { "event" => "run" }, |row, (key, item)| row.with(key, item));
            let events = reset_events(&value, state.field("last"));
            append_log(&data_path("pace-log.jsonl"), [run].into_iter().chain(events).collect())?;
            value
        } else {
            state.get("last").cloned().unwrap_or_else(|| Object::new().into())
        };
        let profiles = report.field("providers").objects();
        let profiles: Object = profiles.map(|p| (text(p.field("id")), p.field("profile").clone())).collect();
        atomic_json(&state_path, &obj! { "profiles" => profiles, "last" => last }.into())?;
    }
    Ok(report)
}

fn amount(window: &Object, key: &str) -> f64 {
    number(window.field(key)).unwrap_or(0.0)
}

/// One line for shell prompts and status bars.
pub fn render_line(report: &Object) -> String {
    let provider = |p: &Object| {
        let mut parts = vec![text(p.field("id")), text(p.field("profile"))];
        for w in p.field("windows").objects().filter(|w| w.text("status") == Some("known")) {
            let hours = amount(w, "hours_left");
            if amount(w, "window_minutes") <= 300.0 {
                parts.push(format!("5h{:.0}%", amount(w, "used")));
            } else {
                let left = if hours < 48.0 { format!("{hours:.0}h") } else { format!("{:.0}d", hours / 24.0) };
                parts.push(format!("w{:+.0} {left}", amount(w, "gap")));
            }
        }
        parts.join(" ")
    };
    format!("QUOTA {}", report.field("providers").objects().map(provider).collect::<Vec<_>>().join(" | "))
}

pub fn render_table(report: &Object) -> String {
    let mut out =
        format!("{:12} {:10} {:24} {:>7} {:>7} {:>7} {:>8}", "PROVIDER", "PROFILE", "WINDOW", "USED", "GAP", "LEFT", "UNUSED");
    for provider in report.field("providers").objects() {
        for window in provider.field("windows").objects() {
            let label = first_truthy([window.field("label")]).unwrap_or(window.field("id"));
            let label = text(label).replace('·', "-");
            let _ = write!(out, "\n{:12} {:10} {label:24} ", text(provider.field("id")), text(provider.field("profile")));
            let _ = if window.text("status") == Some("unknown") {
                write!(out, "unknown")
            } else {
                let [used, gap, left, unused] = ["used", "gap", "hours_left", "projected_unused"].map(|key| amount(window, key));
                write!(out, "{used:6.1}% {gap:+6.1} {left:6.1}h {unused:7.1}%")
            };
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reset_time_that_jitters_is_not_a_reset() {
        let reported = |reset: &str| {
            let window = obj! { "id" => "five_hour", "used" => 40, "ceiling" => 90, "resets_at" => reset };
            Value::from(obj! { "providers" => vec![obj! { "id" => "claude", "windows" => vec![window] }] })
        };
        let old = reported("2026-07-16T15:00:00.120000+00:00");
        assert_eq!(reset_events(&reported("2026-07-16T15:00:00.480000+00:00"), &old).len(), 0);
        assert_eq!(reset_events(&reported("2026-07-16T15:01:00+00:00"), &old).len(), 0);
        assert_eq!(reset_events(&reported("2026-07-16T20:00:00+00:00"), &old).len(), 1);
    }
}
