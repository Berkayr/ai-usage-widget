//! One flat list of every limit a provider reports, built from its windows and meters.
use crate::json::{Object, Value};
use crate::obj;
use crate::schema::{Meter, iso_now, pool, timestamp};
use crate::value::{first_truthy, is_number, nonblank, number, single_line, text, truthy};
use std::fmt::Write;

pub const RESET_CREDITS: &str = "meter/main/reset-credits";
const AMOUNTS: [&str; 3] = ["used", "limit", "remaining"];

pub struct Pool {
    pub id: String,
    label: String,
}

impl Pool {
    pub fn of(provider: &Object, row: &Object) -> Self {
        let raw = row.field("pool");
        let id = nonblank(raw.field("id")).unwrap_or_default();
        let labels = [single_line(raw.field("label")), id.to_owned(), single_line(provider.field("label"))];
        Self {
            id: if id.is_empty() { "main" } else { id }.to_owned(),
            label: labels.into_iter().find(|label| !label.is_empty()).unwrap_or_else(|| "Main".into()),
        }
    }
    pub fn is_main(&self) -> bool {
        self.id == "main"
    }
    fn record(&self) -> Object {
        pool(&self.id, &self.label)
    }
}

/// Percent-encode everything except unreserved characters.
pub fn quote(text: &str) -> String {
    let mut out = String::new();
    for byte in text.replace(crate::json::LONE_SURROGATE, "?").bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => out.push(byte as char),
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

fn row_id(namespace: &str, pool: &Pool, source: &str) -> String {
    format!("{namespace}/{}/{}", quote(&pool.id), quote(source))
}

fn add_freshness(row: &mut Object, provider: &Object, source: &Object) {
    let provider_stale = || truthy(provider.field("stale")) || provider.text("state") == Some("STALE");
    row.set("stale", source.get("stale").map_or_else(provider_stale, truthy));
    let captured = Some(source.field("captured_at")).filter(|v| truthy(v));
    row.set("captured_at", captured.unwrap_or(provider.field("captured_at")));
}

/// The first non-empty name, as text.
fn source_name(row: &Object, fallback: &str) -> String {
    first_truthy([row.field("id"), row.field("label")]).map_or_else(|| fallback.to_owned(), text)
}

fn or_source(label: String, source: &str) -> String {
    if label.is_empty() { source.to_owned() } else { label }
}

fn window_row(provider: &Object, window: &Object, credits: &[&Object], matched: &mut Vec<String>) -> Option<(Object, bool)> {
    let provider_id = provider.text("id").unwrap_or_default();
    let source = source_name(window, "quota");
    if provider_id == "codex" && source == "credits" {
        return None;
    }
    let pool = Pool::of(provider, window);
    let used = number(window.field("used_percent"));
    let reset = timestamp(window.field("resets_at"));
    if used.is_none() && reset.is_none() {
        return None;
    }
    let extra = truthy(window.field("limit_extra")) || truthy(window.field("hidden_by_default")) || !pool.is_main();
    let identity = match window.text("limit_identity") {
        Some(identity) if !identity.is_empty() => identity,
        _ if provider_id == "claude" && pool.is_main() => match source.as_str() {
            "fiveHour" => "five_hour",
            "sevenDay" => "seven_day",
            other => other,
        },
        _ => &source,
    };
    let label = first_truthy(["limit_label", "raw_label", "label"].map(|key| window.field(key)));
    let label = or_source(single_line(label.unwrap_or(&Value::Null)), &source);
    let mut row =
        Meter { used: used.into(), limit: 100.into(), remaining: used.map(|used| 100.0 - used).into(), resets_at: reset.clone() }
            .build(&row_id("window", &pool, identity), &label, "%");
    row.set("primary", !extra);
    row.set("pool", pool.record());
    row.set("window_minutes", window.field("window_minutes"));
    row.set("kind", window.field("kind"));
    row.set("source_window_id", &source);
    add_freshness(&mut row, provider, window);
    if truthy(window.field("estimated")) {
        row.set("estimated", true);
    }
    let credit_id = format!("{source}-credits");
    let credit = credits.iter().rev().find(|meter| meter.text("id") == Some(&credit_id));
    if let Some(credit) = credit.filter(|_| pool.is_main()) {
        let amounts: Object = AMOUNTS.iter().map(|key| ((*key).to_owned(), number(credit.field(key)).into())).collect();
        row.set("credits", amounts);
        row.set("source_meter_id", &credit_id);
        row.set("resets_at", reset.or_else(|| timestamp(credit.field("resets_at"))));
        matched.push(credit_id);
    }
    let canonical = source == identity && used.is_some();
    Some((row, canonical))
}

fn meter_row(provider: &Object, meter: &Object, matched: &[String]) -> Option<Object> {
    let source = source_name(meter, "balance");
    let pool = Pool::of(provider, meter);
    if pool.is_main() && matched.contains(&source) {
        return None;
    }
    let [used, limit, remaining] = AMOUNTS.map(|key| number(meter.field(key)));
    if used.is_none() && limit.is_none() && remaining.is_none() {
        return None;
    }
    let label = or_source(single_line(meter.field("label")), &source);
    let mut row = Meter {
        used: used.into(),
        limit: limit.into(),
        remaining: remaining.into(),
        resets_at: timestamp(meter.field("resets_at")),
    }
    .build(&row_id("meter", &pool, &source), &label, &single_line(meter.field("unit")));
    row.set("primary", pool.is_main() && !truthy(meter.field("hidden_by_default")));
    row.set("pool", pool.record());
    row.set("source_meter_id", &source);
    add_freshness(&mut row, provider, meter);
    Some(row)
}

/// Rows a provider adapter built itself, such as reset credits.
fn adapter_row(provider: &Object, meter: &Object, now: &str) -> Option<Object> {
    if meter.contains("source_window_id") || meter.contains("source_meter_id") || !is_valid(meter) {
        return None;
    }
    let mut row = meter.clone();
    add_freshness(&mut row, provider, meter);
    let mut expiry = timestamp(row.field("expires_at"));
    if let Some(Value::Array(dates)) = row.remove("credit_expiries") {
        let mut future: Vec<String> = dates
            .iter()
            .filter(|date| date.as_str().is_some())
            .filter_map(timestamp)
            .filter(|date| date.as_str() > now)
            .collect();
        future.sort();
        if let Some(first) = future.first() {
            expiry = Some(first.clone());
            row.set("credit_expiries", future);
        }
    }
    match expiry.filter(|expiry| expiry.as_str() > now) {
        Some(expiry) => row.set("expires_at", expiry),
        None => {
            row.remove("expires_at");
        }
    }
    Some(row)
}

fn project(provider: &Object, adapter_rows: &Value) -> Vec<Object> {
    let meters: Vec<&Object> = provider.field("meters").objects().collect();
    let credits = if provider.text("id") == Some("copilot") { meters.as_slice() } else { &[] };
    let mut matched = Vec::new();
    let mut rows: Vec<Object> = Vec::new();
    let position = |rows: &[Object], row: &Object| rows.iter().position(|r| r.field("id") == row.field("id"));
    for window in provider.field("windows").objects() {
        let Some((row, canonical)) = window_row(provider, window, credits, &mut matched) else { continue };
        match position(&rows, &row) {
            None => rows.push(row),
            Some(index) if canonical || rows[index].field("used").is_null() => rows[index] = row,
            Some(_) => {}
        }
    }
    for row in meters.iter().filter_map(|meter| meter_row(provider, meter, &matched)) {
        match position(&rows, &row) {
            None => rows.push(row),
            Some(index) => rows[index] = row,
        }
    }
    let now = iso_now();
    for row in adapter_rows.objects().filter_map(|meter| adapter_row(provider, meter, &now)) {
        if position(&rows, &row).is_none() {
            rows.push(row);
        }
    }
    rows
}

pub fn project_limit_meters(provider: &Object) -> Vec<Object> {
    project(provider, provider.field("limit_meters"))
}

fn is_valid(row: &Object) -> bool {
    let has_text = |row: &Object, keys: &[&str]| keys.iter().all(|key| nonblank(row.field(key)).is_some());
    let pool_ok = match row.field("pool") {
        Value::Null => true,
        Value::Object(pool) => has_text(pool, &["id", "label"]),
        _ => false,
    };
    let amounts = AMOUNTS.map(|key| row.field(key));
    let readable = |value: &&Value| value.is_null() || (is_number(value) && number(value).is_some());
    matches!(row.field("primary"), Value::Bool(_))
        && has_text(row, &["id", "label", "unit"])
        && pool_ok
        && amounts.iter().all(readable)
        && (amounts.iter().any(|value| !value.is_null()) || timestamp(row.field("resets_at")).is_some())
}

/// The stored rows when they are usable, otherwise a fresh projection.
pub fn read_limit_meters(provider: &Object) -> Vec<Object> {
    if let Some(stored) = provider.field("limit_meters").as_array() {
        let rows: Vec<&Object> = stored.iter().filter_map(Value::as_object).collect();
        let unique = |row: &&Object| rows.iter().filter(|r| r.field("id") == row.field("id")).count() == 1;
        if !rows.is_empty() && rows.len() == stored.len() && rows.iter().all(|row| is_valid(row)) && rows.iter().all(unique) {
            return rows.into_iter().cloned().collect();
        }
    }
    project(provider, &Value::Null)
}

/// Reset credits as adapters report them; the summary expiry is the earliest upcoming one.
pub fn reset_credit_row(remaining: impl Into<Value>, pool_label: &str, captured_at: &str) -> Object {
    let mut row = Meter { remaining: remaining.into(), ..Meter::default() }.build(RESET_CREDITS, "Reset credits", "credits");
    row.set("primary", false);
    row.set("pool", obj! { "id" => "main", "label" => pool_label });
    row.set("captured_at", captured_at);
    row.set("stale", false);
    row
}

pub fn add_expiries(row: &mut Object, mut expiries: Vec<String>) {
    expiries.sort();
    if let Some(first) = expiries.first().cloned() {
        row.set("credit_expiries", expiries);
        row.set("expires_at", first);
    }
}

pub fn is_reset_credits(row: &Value) -> bool {
    row.field("id").as_str() == Some(RESET_CREDITS)
}

/// The reset credits of an earlier record, marked stale.
pub fn stale_reset_credits(previous: Option<&Object>) -> Option<Object> {
    let rows = previous?.field("limit_meters").as_array()?;
    let credit = rows.iter().find(|row| is_reset_credits(row))?.as_object()?;
    Some(credit.clone().with("stale", true))
}
