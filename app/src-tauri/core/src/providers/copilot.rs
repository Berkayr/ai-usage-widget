//! GitHub Copilot quota through the existing GitHub CLI login.
use super::Meta;
use super::common::{failed_record, get_json};
use crate::json::{Object, Value};
use crate::process::{run, which};
use crate::schema::{Meter, Record, Window, iso_now, timestamp, unavailable};
use crate::value::{is_encodable, number, strip};
use std::process::Command;
use std::time::Duration;

const URL: &str = "https://api.github.com/copilot_internal/user";

pub fn detect() -> bool {
    which("gh").is_some()
}

/// The reset date as reported and in normalized form.
fn quota_reset(record: &Object) -> Option<(&Value, String)> {
    ["quota_reset_date", "quotaResetDate"].iter().find_map(|key| {
        let raw = record.field(key);
        Some((raw, timestamp(raw)?))
    })
}

fn token() -> Result<String, (&'static str, &'static str)> {
    let mut command = Command::new(which("gh").unwrap_or_else(|| "gh".into()));
    command.args(["auth", "token", "--hostname", "github.com"]);
    let output = run(&mut command, Duration::from_secs(10)).map_err(|_| ("SOURCE_UNAVAILABLE", "GitHub CLI unavailable"))?;
    let text = String::from_utf8(output.stdout).map_err(|_| ("SCHEMA_CHANGED", "GitHub CLI returned invalid text"))?;
    match strip(&text) {
        token if output.code == 0 && !token.is_empty() => Ok(token.to_owned()),
        _ => Err(("AUTH_REQUIRED", "GitHub CLI login to github.com required")),
    }
}

pub fn read(meta: &Meta, previous: Option<&Object>) -> Object {
    if !detect() {
        return unavailable(meta, "NOT_INSTALLED", "GitHub CLI not detected".to_owned());
    }
    let failed = |state: &str, error: &str| failed_record(meta, previous, state, error, None);
    let token = match token() {
        Ok(token) => token,
        Err((state, error)) => return failed(state, error),
    };
    let data = match get_json(URL, &token, &[]) {
        Ok(Value::Object(data)) => data,
        Ok(_) => return failed("SCHEMA_CHANGED", "Unexpected Copilot quota response"),
        Err(error) => return failed(error.state, &error.detail()),
    };
    // The live API uses snake_case; some clients document camelCase. Accept both.
    let quota = match data.either(&["quota_snapshots", "quotaSnapshots"]) {
        Value::Object(quota) => quota,
        Value::Null if ["copilot_plan", "copilotPlan", "login"].iter().any(|key| data.contains(key)) => {
            // A valid account response without quota snapshots: no active Copilot plan.
            let error = Some("No Copilot quota on this account".into());
            return Record { state: "NO_SUBSCRIPTION", source: Some("copilot-usage"), error, ..Record::default() }.build(meta);
        }
        _ => return failed("SCHEMA_CHANGED", "Unexpected Copilot quota response"),
    };
    let account_reset = quota_reset(&data);
    let (mut windows, mut meters) = (Vec::new(), Vec::new());
    for (keys, label) in [(&["premium_interactions", "premiumInteractions"][..], "Premium interactions"), (&["chat"], "Chat")] {
        let Some(item) = keys.iter().find_map(|key| quota.field(key).as_object()) else { continue };
        let remaining = number(item.field("percent_remaining")).or_else(|| number(item.field("percentRemaining")));
        let reset = quota_reset(item).or_else(|| account_reset.clone());
        if let Some(remaining) = remaining.filter(|value| (0.0..=100.0).contains(value)) {
            let window = Window {
                id: keys[0],
                label,
                used: &(100.0 - remaining).into(),
                reset: &reset.as_ref().map(|(_, normalized)| normalized).into(),
                minutes: None,
                kind: "other",
                pool: Some(("main", "Copilot")),
                hidden: false,
            };
            windows.push(window.build());
        }
        let used = number(item.either(&["credits_used", "creditsUsed"]));
        let limit = number(item.either(&["entitlement", "limit"]));
        if used.is_some() || limit.is_some() {
            let as_reported = |raw: &Value| raw.as_str().filter(|text| !text.is_empty() && is_encodable(text)).map(str::to_owned);
            let meter = Meter {
                used: used.into(),
                limit: limit.into(),
                remaining: used.zip(limit).map(|(used, limit)| limit - used).into(),
                resets_at: reset.map(|(raw, normalized)| as_reported(raw).unwrap_or(normalized)),
            };
            meters.push(meter.build(&format!("{}-credits", keys[0]), &format!("{label} credits"), "credits"));
        }
    }
    if windows.is_empty() && meters.is_empty() {
        return failed("SCHEMA_CHANGED", "No recognized Copilot quota values");
    }
    let plan = ["copilot_plan", "copilotPlan"].iter().filter_map(|key| data.text(key)).find(|plan| is_encodable(plan));
    let plan = plan.map(str::to_owned);
    let captured_at = Some(iso_now());
    Record { plan, state: "OK", source: Some("copilot-usage"), captured_at, windows, meters, ..Record::default() }.build(meta)
}
