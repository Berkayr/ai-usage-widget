//! The badge of a provider whose status page reports a problem. Follows `service-status.js`.

use quotacore::json::Object;
use quotacore::time::Stamp;
use quotacore::value::plain_number;
use slint::SharedString;

use crate::desktop::open_page;
use crate::providers::base_id;

/// An older check says nothing about the service now.
const MAX_AGE: f64 = 900.0;

fn page(provider: &str) -> Option<&'static str> {
    match provider {
        "claude" | "anthropic_admin" => Some("https://status.claude.com"),
        "codex" | "openai_admin" => Some("https://status.openai.com"),
        "copilot" => Some("https://www.githubstatus.com"),
        _ => None,
    }
}

/// The provider whose status page the badge opens; empty without a badge.
pub fn badge(provider: &Object, settings: &Object, now: Stamp) -> SharedString {
    let id = base_id(provider);
    let status = provider.field("service_status");
    let is_degraded = matches!(status.text("indicator"), Some("minor" | "major" | "critical" | "maintenance"));
    let is_recent = plain_number(status.field("checked_at")).is_some_and(|at| (0.0..MAX_AGE).contains(&(now.epoch() - at)));
    let is_shown = settings.field("status_badge").field("enabled").is_true() && is_degraded && is_recent && page(id).is_some();
    if is_shown { id.into() } else { SharedString::new() }
}

pub fn open(provider: &str) {
    if let Some(page) = page(provider) {
        open_page(page.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quotacore::json::parse;

    #[test]
    fn a_badge_needs_a_recent_problem_and_the_setting() {
        let object = |text: &str| parse(text).unwrap().as_object().unwrap().clone();
        let now = Stamp::parse("2026-10-31T18:42:00+00:00").unwrap();
        let on = object(r#"{"status_badge":{"enabled":true}}"#);
        let badge_of = |id: &str, indicator: &str, age: f64, settings: &Object| {
            let at = now.epoch() - age;
            let text = format!(r#"{{"id":"{id}","service_status":{{"indicator":"{indicator}","checked_at":{at}}}}}"#);
            badge(&object(&text), settings, now).to_string()
        };
        assert_eq!(badge_of("claude", "minor", 60.0, &on), "claude");
        assert_eq!(badge_of("claude", "none", 60.0, &on), "");
        assert_eq!(badge_of("claude", "major", 900.0, &on), "");
        assert_eq!(badge_of("claude", "major", -5.0, &on), "");
        assert_eq!(badge_of("deepseek", "major", 60.0, &on), "");
        assert_eq!(badge_of("claude", "minor", 60.0, &Object::new()), "");
    }
}
