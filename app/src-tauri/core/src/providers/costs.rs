//! Month-to-date organization spend. A total is published only when every page was read.
use super::Meta;
use super::common::{api_key, failed_record, get_json, usd_amount};
use crate::json::{Object, Value};
use crate::limit_meters::quote;
use crate::schema::{Meter, Record, iso_now};
use crate::time::{Day, Stamp};
use crate::value::{is_encodable, strip};
use std::time::Instant;

const MAX_PAGES: usize = 5;

struct Report<'a> {
    env_name: &'a str,
    url: String,
    amount: fn(&Object) -> Option<f64>,
    divisor: f64,
    anthropic: bool,
}

/// A single-page report may omit the pagination flag; a later page never may.
fn has_more(page: &Object, first: bool) -> Option<bool> {
    match page.get("has_more") {
        Some(Value::Bool(more)) => Some(*more),
        None if first && page.field("next_page").is_null() => Some(false),
        _ => None,
    }
}

fn page_total(page: &Object, amount: fn(&Object) -> Option<f64>) -> Option<f64> {
    let mut total = 0.0;
    for bucket in page.field("data").as_array()? {
        for row in bucket.field("results").as_array()? {
            total += amount(row.as_object()?)?;
        }
    }
    Some(total)
}

fn read_total(report: &Report, key: &str) -> Result<f64, (&'static str, String)> {
    let changed = |message: &str| ("SCHEMA_CHANGED", message.to_owned());
    let headers = [("x-api-key", key), ("anthropic-version", "2023-06-01")];
    let headers = if report.anthropic { &headers[..] } else { &[] };
    let started = Instant::now();
    let mut total = 0.0;
    let mut cursors: Vec<String> = Vec::new();
    for index in 0..MAX_PAGES {
        // The desktop app stops a collection after 120 seconds and would lose every provider's update.
        if started.elapsed().as_secs() >= 20 {
            return Err(("SOURCE_UNAVAILABLE", "Cost report took too long".into()));
        }
        let page = cursors.last().map(|cursor| format!("&page={}", quote(cursor).replace("%20", "+")));
        let url = format!("{}{}", report.url, page.unwrap_or_default());
        let payload = get_json(&url, key, headers).map_err(|error| (error.state, error.message))?;
        let read = payload.as_object().and_then(|page| Some((has_more(page, index == 0)?, page_total(page, report.amount)?)));
        let (more, sum) = read.ok_or_else(|| changed("Unexpected cost report response"))?;
        total += sum;
        if !total.is_finite() {
            return Err(changed("Unexpected cost report response"));
        }
        if !more {
            return Ok(total / report.divisor);
        }
        let cursor = payload.text("next_page").filter(|cursor| !strip(cursor).is_empty() && is_encodable(cursor));
        let cursor = cursor.filter(|cursor| !cursors.iter().any(|seen| seen == cursor));
        cursors.push(cursor.ok_or_else(|| changed("Invalid cost report page cursor"))?.to_owned());
    }
    Err(("SOURCE_UNAVAILABLE", "Cost report exceeds the page limit".into()))
}

fn read(meta: &Meta, previous: Option<&Object>, report: Report) -> Object {
    let result = match api_key(meta.id, report.env_name) {
        Some(key) => read_total(&report, &key),
        None => Err(("AUTH_REQUIRED", "API key not configured".into())),
    };
    match result {
        Ok(spent) => {
            let meters = vec![Meter { used: spent.into(), ..Meter::default() }.build("month-spend", "This month", "USD")];
            Record { state: "OK", source: Some("api"), captured_at: Some(iso_now()), meters, ..Record::default() }.build(meta)
        }
        Err((state, error)) => failed_record(meta, previous, state, &error, None),
    }
}

fn month_start() -> Day {
    let (year, month, _) = Stamp::now().day().civil();
    Day::from_civil(year, month, 1).expect("the first of a month exists")
}

/// The currency defaults to dollars; any other currency invalidates the report.
fn currency(row: &Object) -> Value {
    row.get("currency").cloned().unwrap_or_else(|| "USD".into())
}

pub fn openai(meta: &Meta, previous: Option<&Object>) -> Object {
    let start = month_start().0 * 86400;
    let url = format!("https://api.openai.com/v1/organization/costs?start_time={start}&bucket_width=1d&limit=31");
    let amount = |row: &Object| {
        let amount = row.field("amount").as_object()?;
        usd_amount(amount.field("value"), &currency(amount))
    };
    read(meta, previous, Report { env_name: "OPENAI_ADMIN_KEY", url, amount, divisor: 1.0, anthropic: false })
}

pub fn anthropic(meta: &Meta, previous: Option<&Object>) -> Object {
    let start = quote(&format!("{}T00:00:00Z", month_start().iso()));
    let url = format!("https://api.anthropic.com/v1/organizations/cost_report?starting_at={start}&bucket_width=1d&limit=31");
    // Cents; the finite total is divided once, so a sum cannot overflow after scaling.
    let amount = |row: &Object| usd_amount(row.field("amount"), &currency(row));
    read(meta, previous, Report { env_name: "ANTHROPIC_ADMIN_KEY", url, amount, divisor: 100.0, anthropic: true })
}
