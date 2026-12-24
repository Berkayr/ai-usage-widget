//! Time-to-limit projections for quota windows.
use crate::json::{Object, Value};
use crate::obj;
use crate::quota_history::Sample;
use crate::samples::{RECENT_AGE, SeriesKey, capture, date};
use crate::time::Stamp;
use crate::value::{plain_number, round_to, text, truthy};

const MAX_MINUTES: f64 = 30.0 * 1440.0;

/// Minutes in the window, from its field or its usual names.
pub fn window_length(window: &Object) -> Option<i64> {
    let length = plain_number(window.field("window_minutes"));
    if let Some(length) = length.filter(|length| (1.0..=crate::value::MAX_WINDOW_MINUTES as f64).contains(length)) {
        return Some(length as i64);
    }
    let hint = ["kind", "id", "label"].map(|key| window.get(key).map(text).unwrap_or_default()).join(" ").to_lowercase();
    let has = |names: &[&str]| names.iter().any(|name| hint.contains(name));
    if has(&["session", "5h", "five_hour"]) { Some(300) } else { has(&["week", "7d", "seven_day"]).then_some(10080) }
}

/// Usage per second since the earliest recent sample of the same quota period.
fn recent_rate(key: &SeriesKey, used: f64, reset: Stamp, now: f64, samples: &[Sample]) -> Option<f64> {
    let same_period = |sample: &&Sample| {
        let prior = sample.reset.as_deref().and_then(Stamp::parse);
        prior.is_some_and(|prior| prior.since(reset).abs() <= 60.0)
    };
    let earliest = samples
        .iter()
        .filter(|s| (now - RECENT_AGE..=now).contains(&s.time) && (0.0..=100.0).contains(&s.used))
        .filter(|s| SeriesKey::of_sample(s) == *key)
        .filter(same_period)
        .min_by(|a, b| a.time.total_cmp(&b.time))?;
    let (span, delta) = (now - earliest.time, used - earliest.used);
    (span >= 600.0 && delta >= 1.0).then(|| delta / span)
}

/// Project one window from its current usage and the recent samples.
pub fn calculate_forecast(provider: &Object, window: &Object, now: Stamp, samples: &[Sample]) -> Option<Object> {
    if provider.text("state") != Some("OK") || truthy(provider.field("stale")) || truthy(window.field("hidden_by_default")) {
        return None;
    }
    let used = plain_number(window.field("used_percent")).filter(|used| *used > 0.0 && *used < 100.0)?;
    let reset = date(window.field("resets_at"))?;
    let length = window_length(window)? as f64 * 60.0;
    let captured = capture(provider, window, Some(now.utc()))?;
    if !(0.0..=600.0).contains(&now.since(captured))
        || reset <= now
        || truthy(window.field("stale"))
        || truthy(window.field("estimated"))
    {
        return None;
    }
    let now = captured;
    let remaining = reset.since(now);
    let elapsed = (length - remaining).max(0.0);
    let expected = 100.0 * elapsed / length;
    let key = SeriesKey::of_row(provider, window);
    let (rate, method) = match recent_rate(&key, used, reset, now.epoch(), samples) {
        Some(rate) => (rate, "recent"),
        None => {
            let minimum = if length >= 86400.0 { 86400.0 } else { 0.0 };
            if elapsed < (length * 0.05).max(600.0).max(minimum) {
                return None;
            }
            (used / elapsed, "window_avg")
        }
    };
    if rate <= 0.0 || !rate.is_finite() {
        return None;
    }
    let seconds = (100.0 - used) / rate;
    let will_last = seconds >= remaining;
    let minutes = (seconds / 60.0).min(MAX_MINUTES);
    let whole = |value: f64| Value::Int(value.round_ties_even() as i128);
    let mut forecast = obj! {
        "method" => method,
        "rate_per_hour" => rate * 3600.0,
        "minutes_to_limit" => if will_last { Value::Null } else { whole(minutes) },
        "exhausts_at" => if will_last { None } else { now.plus_minutes(minutes).map(Stamp::iso) },
        "will_last" => will_last,
        "projected_at_reset" => whole((used + rate * remaining).min(999.0)),
        "pace_expected" => expected,
        "pace_delta" => round_to(used - expected, 1),
        "computed_at" => now.iso(),
    };
    if !will_last && seconds / 60.0 >= MAX_MINUTES {
        forecast.set("uncapped_minutes_to_limit", seconds / 60.0);
    }
    Some(forecast)
}

/// Apply a change to every window record of a snapshot.
fn each_window(snapshot: &mut Object, change: impl Fn(&Object, &mut Object)) {
    let Some(Value::Array(providers)) = snapshot.get_mut("providers") else { return };
    for provider in providers.iter_mut().filter_map(Value::as_object_mut) {
        let Some(Value::Array(mut windows)) = provider.get("windows").cloned() else { continue };
        windows.iter_mut().filter_map(Value::as_object_mut).for_each(|window| change(provider, window));
        provider.set("windows", windows);
    }
}

pub fn attach_forecasts(snapshot: &mut Object, now: Stamp, samples: Option<&[Sample]>) {
    each_window(snapshot, |provider, window| {
        window.remove("forecast");
        if let Some(forecast) = samples.and_then(|samples| calculate_forecast(provider, window, now, samples)) {
            window.set("forecast", forecast);
        }
    });
}

/// The snapshot without the fields that change on every computation.
pub fn snapshot_content(snapshot: &Object) -> Object {
    let mut content = snapshot.clone();
    content.remove("generated_at");
    each_window(&mut content, |_, window| {
        if let Some(Value::Object(forecast)) = window.get_mut("forecast") {
            forecast.remove("computed_at");
        }
    });
    content
}
