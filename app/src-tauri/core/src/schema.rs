//! Snapshot schema v1: normalized provider records, quota windows and meters.
//!
//! Unknown usage stays null and is never written as zero. The reference collector documents every field.
use crate::json::{Object, Value, compact};
use crate::obj;
use crate::providers::Meta;
use crate::time::Stamp;
use crate::value::{nonblank, number, plain_number, quota_minutes};
use sha2::{Digest, Sha256};

pub const SCHEMA_VERSION: i64 = 1;

pub fn canonical_window_id<'a>(provider: &str, window: &'a str) -> &'a str {
    match window {
        "fiveHour" | "five_hour" if provider == "claude" => "five",
        "sevenDay" | "seven_day" if provider == "claude" => "seven",
        _ => window,
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    crate::paths::hex(&Sha256::digest(bytes))
}

pub fn identity_digest(parts: Vec<Value>) -> String {
    sha256_hex(compact(&Value::Array(parts), true).as_bytes())
}

/// A digest that tells accounts apart without storing who they belong to.
pub fn account_key(provider: &Object) -> Option<String> {
    let account = provider.field("account");
    let name = match account {
        Value::Object(fields) => ["id", "account_id", "email", "organization", "organisation", "name", "label"]
            .iter()
            .find_map(|key| nonblank(fields.field(key))),
        _ => nonblank(account),
    }?;
    Some(identity_digest(vec![provider.field("id").clone(), name.into()]))
}

pub fn iso_now() -> String {
    Stamp::now().iso()
}

/// UTC time from epoch seconds or ISO text.
pub fn instant(value: &Value) -> Option<Stamp> {
    match value {
        Value::Str(text) => Stamp::parse(text)?.checked_utc(),
        _ => Stamp::from_epoch(plain_number(value)?),
    }
}

pub fn timestamp(value: &Value) -> Option<String> {
    instant(value).map(Stamp::iso)
}

#[derive(Default)]
pub struct Record<'a> {
    pub plan: Option<String>,
    pub state: &'a str,
    pub source: Option<&'a str>,
    /// When the provider measured the quota; also the last successful reading.
    pub captured_at: Option<String>,
    pub stale: bool,
    pub error: Option<String>,
    pub windows: Vec<Object>,
    pub meters: Vec<Object>,
}

impl Record<'_> {
    pub fn build(self, meta: &Meta) -> Object {
        obj! {
            "id" => meta.id, "label" => meta.label, "plan" => self.plan, "state" => self.state,
            "source" => self.source, "captured_at" => self.captured_at.clone(),
            "last_success_at" => self.captured_at, "stale" => self.stale, "error" => self.error,
            "windows" => self.windows, "category" => meta.category, "meters" => self.meters,
            "experimental" => meta.experimental, "auth" => meta.auth,
        }
    }
}

/// A record without a reading.
pub fn unavailable(meta: &Meta, state: &str, error: impl Into<Option<String>>) -> Object {
    Record { state, error: error.into(), ..Record::default() }.build(meta)
}

#[derive(Default)]
pub struct Meter {
    pub used: Value,
    pub limit: Value,
    pub remaining: Value,
    pub resets_at: Option<String>,
}

impl Meter {
    pub fn build(self, id: &str, label: &str, unit: &str) -> Object {
        let measured = |value: Value| if number(&value).is_some() { value } else { Value::Null };
        obj! {
            "id" => id, "label" => label, "unit" => unit, "used" => measured(self.used),
            "limit" => measured(self.limit), "remaining" => measured(self.remaining), "resets_at" => self.resets_at,
        }
    }
}

pub fn pool(id: &str, label: &str) -> Object {
    obj! { "id" => id, "label" => label }
}

pub struct Window<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub used: &'a Value,
    pub reset: &'a Value,
    pub minutes: Option<i128>,
    pub kind: &'a str,
    /// Identifier and label of the quota this window draws from.
    pub pool: Option<(&'a str, &'a str)>,
    pub hidden: bool,
}

impl Window<'_> {
    /// Negative or unreadable usage is unknown; usage above the limit is full.
    pub fn build(self) -> Object {
        let used = number(self.used).filter(|used| *used >= 0.0).map(|used| used.min(100.0).abs());
        let reset = timestamp(self.reset);
        let hidden = self.hidden || (used.is_none() && reset.is_none());
        let minutes = self.minutes.and_then(|minutes| quota_minutes(&minutes.into()));
        let mut window = obj! {
            "id" => self.id, "label" => self.label, "used_percent" => used,
            "resets_at" => reset, "window_minutes" => minutes, "kind" => self.kind,
        };
        if let Some((id, label)) = self.pool.filter(|(id, label)| !id.is_empty() && !label.is_empty()) {
            window.set("pool", pool(id, label));
        }
        if hidden {
            window.set("hidden_by_default", true);
        }
        window
    }
}

pub fn snapshot(providers: Vec<Object>) -> Object {
    obj! { "schema" => SCHEMA_VERSION, "generated_at" => iso_now(), "providers" => providers }
}
