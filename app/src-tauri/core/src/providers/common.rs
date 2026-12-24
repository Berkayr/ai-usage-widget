//! Helpers shared by the provider adapters.
use super::Meta;
use crate::http::{self, Failure, Options, retry_after_seconds};
use crate::json::{self, Object, Value};
use crate::paths::{config_dir, read_marked_object};
use crate::privacy::is_private_model_label;
use crate::schema::{Record, instant};
use crate::time::Stamp;
use crate::value::{is_writable, nonblank, number, squeeze, strip, truthy};
use std::time::Duration;

fn env_key(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|value| strip(&value).to_owned()).filter(|value| !value.is_empty())
}

pub fn detect_api_key(env_name: &str) -> bool {
    env_key(env_name).is_some() || config_dir().join("secrets.json").is_file()
}

/// The environment wins over the local key store.
pub fn api_key(provider: &str, env_name: &str) -> Option<String> {
    env_key(env_name).or_else(|| {
        let stored = read_marked_object(&config_dir().join("secrets.json"))?;
        nonblank(stored.field(provider)).map(str::to_owned)
    })
}

/// Keep the earlier measurements as stale, or report the failure alone.
pub fn failed_record(meta: &Meta, previous: Option<&Object>, state: &str, error: &str, source: Option<&str>) -> Object {
    match previous {
        Some(previous) if truthy(previous.field("windows")) || truthy(previous.field("meters")) => {
            previous.clone().with("state", state).with("stale", true).with("error", error)
        }
        _ => Record { state, error: Some(error.into()), source, ..Record::default() }.build(meta),
    }
}

/// The record state for an HTTP status or a provider's own error code.
pub fn error_state(code: &Value) -> &'static str {
    let is = |status: i64| *code == Value::from(status);
    if is(401) || is(403) {
        "AUTH_REQUIRED"
    } else if is(429) {
        "RATE_LIMITED"
    } else {
        "SOURCE_UNAVAILABLE"
    }
}

/// Printable ASCII without spaces, so a stored key cannot inject header text.
pub fn is_valid_token(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_graphic())
}

pub struct RequestError {
    pub state: &'static str,
    pub message: String,
    retry_after: Option<String>,
}

impl RequestError {
    fn new(state: &'static str, message: impl Into<String>) -> Self {
        Self { state, message: message.into(), retry_after: None }
    }
    /// The message plus the wait the server asked for.
    pub fn detail(&self) -> String {
        match retry_after_seconds(self.retry_after.as_deref()) {
            Some(seconds) if self.state == "RATE_LIMITED" => format!("{}; Retry-After: {seconds}", self.message),
            _ => self.message.clone(),
        }
    }
}

pub fn get_json(url: &str, key: &str, extra: &[(&str, &str)]) -> Result<Value, RequestError> {
    let rejected = || RequestError::new("AUTH_REQUIRED", "Provider rejected credentials");
    if !is_valid_token(key) {
        return Err(rejected());
    }
    let bearer = format!("Bearer {key}");
    let mut headers = vec![("Authorization", bearer.as_str()), ("Accept", "application/json"), ("User-Agent", "quotacore/0.2")];
    headers.extend_from_slice(extra);
    let options = Options { headers: &headers, timeout: Duration::from_secs(15), proxy: true };
    let body = http::get(url, &options).map_err(|failure| match failure {
        Failure::Status { code: 401 | 403, .. } => rejected(),
        Failure::Status { code: 429, retry_after } => {
            RequestError { retry_after, ..RequestError::new("RATE_LIMITED", "Provider rate limited the request") }
        }
        Failure::Status { code, .. } => RequestError::new("SOURCE_UNAVAILABLE", format!("Provider returned HTTP {code}")),
        Failure::Unavailable => RequestError::new("SOURCE_UNAVAILABLE", "Provider request unavailable"),
        Failure::TooLarge => RequestError::new("SCHEMA_CHANGED", "Provider returned invalid JSON"),
    })?;
    json::parse_bytes(&body).map_err(|_| RequestError::new("SCHEMA_CHANGED", "Provider returned invalid JSON"))
}

/// Whether a stored local history summary can be reused for up to 30 minutes.
pub fn is_fresh_history(history: &Value) -> bool {
    let Some(computed) = history.text("computed_at").and_then(Stamp::parse) else { return false };
    if history.field("models").objects().any(|row| row.text("model").is_some_and(is_private_model_label)) {
        return false;
    }
    let now = Stamp::now();
    let day = |stamp: Stamp| stamp.local().map(Stamp::day);
    // Hourly usage belongs to a single local day.
    (0.0..1800.0).contains(&now.since(computed)) && day(computed) == day(now) && is_writable(history)
}

/// Attach the local history a user allowed, reusing a fresh summary from the previous record.
pub fn attach_history(record: &mut Object, previous: Option<&Object>, allowed: bool, compute: fn() -> Option<Object>) {
    let stored = previous.map(|previous| previous.field("history")).filter(|history| allowed && is_fresh_history(history));
    record.remove("history");
    if let Some(history) = stored {
        record.set("history", history);
    } else if let Some(history) = allowed.then(compute).flatten() {
        record.set("history", history);
    }
}

pub fn kind_for(label: &str, minutes: Option<i128>) -> &'static str {
    let text = label.to_lowercase();
    let minutes = minutes.unwrap_or(0);
    if minutes >= 10080 || text.contains("week") || text.contains("7-day") {
        "weekly"
    } else if text.contains("session") || (1..=360).contains(&minutes) {
        "session"
    } else if text.contains("model") {
        "model"
    } else {
        "other"
    }
}

pub fn safe_error(message: &str) -> Option<String> {
    let text: String = squeeze(message).chars().take(180).collect();
    (!message.is_empty()).then_some(text)
}

pub fn usd_amount(value: &Value, currency: &Value) -> Option<f64> {
    (currency.as_str()?.to_uppercase() == "USD").then(|| number(value))?
}

/// The first key holding non-blank text.
pub fn first_text<'a>(object: &'a Object, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| nonblank(object.field(key)))
}

pub fn has_reading(window: &Object) -> bool {
    !window.field("used_percent").is_null()
}

/// Keep writable stale data and mark expired quota windows as estimated zero.
pub fn estimate_expired_windows(record: &Object) -> Object {
    let now = Stamp::now();
    let writable = |row: &&Object| row.iter().all(|(key, value)| crate::value::is_encodable(key) && is_writable(value));
    let mut result: Object = record
        .iter()
        .filter(|(key, value)| !matches!(*key, "meters" | "windows") && crate::value::is_encodable(key) && is_writable(value))
        .map(|(key, value)| (key.to_owned(), value.clone()))
        .collect();
    if let Some(meters) = record.get("meters") {
        result.set("meters", meters.objects().filter(writable).cloned().collect::<Vec<_>>());
    }
    let windows = record.field("windows").objects().filter(writable).map(|window| {
        let mut item = window.clone();
        let expired = instant(item.field("resets_at")).is_some_and(|reset| reset < now);
        if expired && number(item.field("used_percent")).is_some() {
            item.set("used_percent", 0.0);
            item.set("estimated", true);
        }
        item
    });
    result.set("windows", windows.collect::<Vec<_>>());
    result
}
