//! Providers that answer one request made with a stored API key.
use super::Meta;
use super::common::{RequestError, api_key, error_state, failed_record, get_json, has_reading, kind_for};
use crate::json::{Object, Value};
use crate::schema::{Meter, Record, Window, iso_now};
use crate::value::{is_encodable, number, plain_number, strip, truthy};

type Failure = (&'static str, String);

fn changed(message: &str) -> Failure {
    ("SCHEMA_CHANGED", message.into())
}

/// Read with the provider's key, turning every failure into a stale or empty record.
fn with_key(
    meta: &Meta,
    previous: Option<&Object>,
    env_name: &str,
    read: impl FnOnce(&str) -> Result<Record<'static>, Failure>,
) -> Object {
    let result = match api_key(meta.id, env_name) {
        Some(key) => read(&key),
        None => Err(("AUTH_REQUIRED", "API key not configured".into())),
    };
    match result {
        Ok(record) => record.build(meta),
        Err((state, error)) => failed_record(meta, previous, state, &error, None),
    }
}

fn plain(error: RequestError) -> Failure {
    (error.state, error.message)
}
fn detailed(error: RequestError) -> Failure {
    (error.state, error.detail())
}

fn reading(windows: Vec<Object>, meters: Vec<Object>) -> Record<'static> {
    Record { state: "OK", source: Some("api"), captured_at: Some(iso_now()), windows, meters, ..Record::default() }
}

fn balance(id: &str, label: &str, currency: &str, remaining: f64) -> Object {
    Meter { remaining: remaining.into(), ..Meter::default() }.build(id, label, currency)
}

pub fn openrouter(meta: &Meta, previous: Option<&Object>) -> Object {
    let mut credits_state = None;
    let record = with_key(meta, previous, "OPENROUTER_API_KEY", |key| {
        let data = get_json("https://openrouter.ai/api/v1/key", key, &[]).map_err(detailed)?;
        let fields = ["usage", "limit", "limit_remaining"];
        let value = data.field("data").as_object().filter(|value| fields.iter().any(|field| value.contains(field)));
        let value = value.ok_or_else(|| changed("Unexpected key usage response"))?;
        let [used, limit, remaining] = fields.map(|field| number(value.field(field)));
        let mut meters = Vec::new();
        if used.is_some() || limit.is_some() || remaining.is_some() {
            let meter = Meter { used: used.into(), limit: limit.into(), remaining: remaining.into(), resets_at: None };
            meters.push(meter.build("key-usage", "API key usage", "USD"));
        }
        match get_json("https://openrouter.ai/api/v1/credits", key, &[]) {
            Ok(credits) => {
                let amount = |field| number(credits.field("data").field(field));
                if let (Some(total), Some(spent)) = (amount("total_credits"), amount("total_usage")) {
                    let left =
                        Some(total - spent).filter(|left| left.is_finite()).map(|left| if left > 0.0 { left } else { 0.0 });
                    let meter = Meter { used: spent.into(), limit: total.into(), remaining: left.into(), resets_at: None };
                    meters.push(meter.build("account-credits", "Account credits", "USD"));
                }
            }
            Err(error) => credits_state = Some(error.state),
        }
        Ok(reading(Vec::new(), meters))
    });
    let has_meters = truthy(record.field("meters"));
    if has_meters || record.text("state") != Some("OK") {
        return record;
    }
    let error = "No numeric balance values returned by key usage or account credits endpoints";
    let had_meters = previous.is_some_and(|previous| truthy(previous.field("meters")));
    match credits_state.or(had_meters.then_some("STALE")) {
        Some(state) => failed_record(meta, previous, state, error, Some("api")),
        None => Record { state: "OK", source: Some("api"), error: Some(error.into()), ..Record::default() }.build(meta),
    }
}

pub fn deepseek(meta: &Meta, previous: Option<&Object>) -> Object {
    with_key(meta, previous, "DEEPSEEK_API_KEY", |key| {
        let data = get_json("https://api.deepseek.com/user/balance", key, &[]).map_err(detailed)?;
        let entries = data.field("balance_infos").as_array().filter(|entries| !entries.is_empty());
        let entries = entries.ok_or_else(|| changed("Unexpected balance response"))?;
        let meter = |(index, item): (usize, &Value)| {
            let currency = item.text("currency").filter(|text| !strip(text).is_empty() && is_encodable(text))?;
            let id = format!("balance-{}-{index}", currency.to_lowercase());
            Some(balance(&id, &format!("{currency} balance"), currency, number(item.field("total_balance"))?))
        };
        let meters: Option<Vec<Object>> = entries.iter().enumerate().map(meter).collect();
        Ok(reading(Vec::new(), meters.ok_or_else(|| changed("Unexpected currency balance response"))?))
    })
}

/// The share of a Z.ai limit that is used, from its percentage or its counters.
fn zai_percent(item: &Object) -> Option<f64> {
    number(item.field("percentage")).filter(|percent| *percent >= 0.0).or_else(|| {
        let total = number(item.field("usage")).filter(|total| *total > 0.0)?;
        let used = number(item.field("currentValue")).filter(|used| *used >= 0.0)?;
        Some((used / total).min(1.0) * 100.0)
    })
}

fn zai_window(item: &Object) -> Option<Object> {
    let kind = item.get("type").map_or(Some("limit"), Value::as_str);
    let kind = kind.filter(|kind| !strip(kind).is_empty() && is_encodable(kind))?;
    let percent = zai_percent(item)?;
    let (id, label, minutes) = match kind {
        "TOKENS_LIMIT" => ("session".to_owned(), "5-hour session", Some(300)),
        "TIME_LIMIT" => (kind.to_lowercase(), "Tool calls (monthly)", None),
        _ => (kind.to_lowercase(), kind, None),
    };
    let raw_reset = item.field("nextResetTime");
    // Large values are milliseconds.
    let milliseconds = plain_number(raw_reset).filter(|reset| *reset > 100_000_000_000.0);
    let window = Window {
        id: &id,
        label,
        used: &percent.into(),
        reset: &milliseconds.map_or_else(|| raw_reset.clone(), |reset| (reset / 1000.0).into()),
        minutes,
        kind: kind_for(label, minutes),
        pool: Some(("main", "Z.ai")),
        hidden: false,
    }
    .build();
    debug_assert!(has_reading(&window));
    Some(if matches!(kind, "TOKENS_LIMIT" | "TIME_LIMIT") { window } else { window.with("limit_extra", true) })
}

pub fn zai(meta: &Meta, previous: Option<&Object>) -> Object {
    with_key(meta, previous, "ZAI_API_KEY", |key| {
        let data = get_json("https://api.z.ai/api/monitor/usage/quota/limit", key, &[]).map_err(plain)?;
        if matches!(data.field("success"), Value::Bool(false)) {
            return Err((error_state(data.field("code")), "Provider rejected the request".into()));
        }
        let limits = data.field("data").field("limits");
        limits.as_array().ok_or_else(|| changed("Unexpected quota response"))?;
        let windows: Vec<Object> = limits.objects().filter_map(zai_window).collect();
        if windows.is_empty() {
            return Err(changed("No recognized quota windows"));
        }
        Ok(reading(windows, Vec::new()))
    })
}

pub fn moonshot(meta: &Meta, previous: Option<&Object>) -> Object {
    with_key(meta, previous, "MOONSHOT_API_KEY", |key| {
        let data = get_json("https://api.moonshot.ai/v1/users/me/balance", key, &[]).map_err(plain)?;
        let code = data.field("code");
        if !code.is_null() && *code != Value::Int(0) {
            return Err((error_state(code), "Provider rejected the request".into()));
        }
        let remaining = number(data.field("data").field("available_balance"));
        let remaining = remaining.ok_or_else(|| changed("Unexpected balance response"))?;
        Ok(reading(Vec::new(), vec![balance("balance", "Available balance", "USD", remaining)]))
    })
}

pub fn siliconflow(meta: &Meta, previous: Option<&Object>) -> Object {
    with_key(meta, previous, "SILICONFLOW_API_KEY", |key| {
        let data = get_json("https://api.siliconflow.cn/v1/user/info", key, &[]).map_err(plain)?;
        let code = data.field("code");
        if matches!(code, Value::Bool(_)) {
            return Err(changed("Unexpected balance response"));
        }
        if !code.is_null() && *code != Value::Int(0) && *code != Value::Int(20000) {
            // An unrecognized body code is a response-format problem, not an outage.
            let state = Some(error_state(code)).filter(|state| *state != "SOURCE_UNAVAILABLE");
            return Err((state.unwrap_or("SCHEMA_CHANGED"), "Provider rejected the request".into()));
        }
        let account = data.field("data").as_object();
        let remaining = account.and_then(|account| number(account.either(&["totalBalance", "balance"])));
        let remaining = remaining.ok_or_else(|| changed("Unexpected balance response"))?;
        Ok(reading(Vec::new(), vec![balance("balance", "Total balance", "CNY", remaining)]))
    })
}
