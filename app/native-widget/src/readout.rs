//! What the tray icon says about the snapshot. Follows `tray/model.rs` of the desktop app.

use quotacore::json::{Object, Value};
use quotacore::time::Stamp;
use quotacore::value::{nonblank, plain_number};

use crate::{model, providers};

/// Older values are not shown as current.
const MAX_AGE: f64 = 600.0;

#[derive(Debug, Default, PartialEq)]
pub struct Readout {
    /// None when no provider has a current value.
    pub percent: Option<f64>,
    pub is_ring: bool,
    pub tooltip: String,
}

impl Readout {
    pub fn of(snapshot: &Object, settings: &Object, now: Stamp) -> Self {
        let options = options(snapshot, settings);
        let readings: Vec<Reading> = options.iter().map(|provider| Reading::of(provider, snapshot, settings, now)).collect();
        let lines: Vec<String> = readings.iter().map(|reading| reading.line(settings, now)).collect();
        Self {
            percent: main(&readings, settings).and_then(Reading::current),
            is_ring: settings.field("tray").text("style") == Some("ring"),
            tooltip: if lines.is_empty() { "AI Usage · No provider readings".into() } else { lines.join("\n") },
        }
    }
}

/// The provider that the settings chose, or else the first with the highest current value.
pub fn main<'a, 'b>(readings: &'b [Reading<'a>], settings: &Object) -> Option<&'b Reading<'a>> {
    let wanted = settings.field("tray").text("provider");
    let chosen = readings.iter().find(|reading| reading.provider.text("id") == wanted && !reading.needs_sign_in());
    let rank = |reading: &Reading| (reading.is_current, reading.used.unwrap_or(-1.0));
    chosen.or_else(|| {
        readings.iter().rev().max_by(|a, b| {
            let (a, b) = (rank(a), rank(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        })
    })
}

/// The providers the tray speaks about, in the order of the settings.
pub fn options(snapshot: &Object, settings: &Object) -> Vec<Object> {
    let place = |provider: &Object, key: &str| {
        let ids = settings.field(key).as_array().unwrap_or_default();
        ids.iter().position(|id| id.as_str() == provider.text("id"))
    };
    let hides_account = settings.field("privacy").field("hide_account").is_true();
    let all = snapshot.field("providers").objects().cloned().enumerate();
    let all = all.map(|(index, provider)| if hides_account { providers::anonymous(provider, index) } else { provider });
    let mut options: Vec<Object> = all
        .filter(|provider| {
            nonblank(provider.field("id")).is_some()
                && !matches!(provider.text("state"), None | Some("DISABLED" | "NOT_INSTALLED"))
                && provider.field("enabled") != &Value::Bool(false)
                && place(provider, "hiddenProviders").is_none()
        })
        .collect();
    options.sort_by_key(|provider| place(provider, "providerOrder").unwrap_or(usize::MAX));
    options
}

/// The windows the settings let the tray show.
pub fn shown_windows<'a>(provider: &'a Object, settings: &Object) -> Vec<&'a Object> {
    let id = provider.text("id").unwrap_or_default();
    let shows_extra = settings.field("showExtraWindows").is_true();
    let hidden = settings.field("hiddenProviders").as_array().unwrap_or_default();
    let is_extra = |window: &Object| window.field("hidden_by_default").is_true();
    let is_shown = |window: &&Object| {
        let pool = providers::pool_of(window);
        let choice = settings.field("limitVisibility").field(&format!("{id}/{pool}"));
        if choice == &Value::Bool(false) || hidden.iter().any(|entry| entry.as_str() == Some(&format!("{id}~{pool}"))) {
            return false;
        }
        let has_value = !window.field("used_percent").is_null();
        if pool == "main" {
            return !is_extra(window) || (shows_extra && has_value);
        }
        let is_usual = |other: &Object| providers::pool_of(other) == pool && !is_extra(other);
        has_value && (choice.is_true() || shows_extra || provider.field("windows").objects().any(is_usual))
    };
    provider.field("windows").objects().filter(is_shown).collect()
}

fn time(value: &Value) -> Option<Stamp> {
    value.as_str().and_then(Stamp::parse)
}

/// When a quota was measured.
pub fn captured(provider: &Object, row: Option<&Object>) -> Option<Stamp> {
    let of_provider = || time(provider.field("captured_at")).or_else(|| time(provider.field("last_success_at")));
    row.and_then(|row| row.get("captured_at")).map_or_else(of_provider, time)
}

fn is_usable(provider: &Object, snapshot: &Object, now: Stamp) -> bool {
    provider.text("state") == Some("OK")
        && !provider.field("stale").is_true()
        && time(snapshot.field("generated_at")).is_none_or(|at| (0.0..=MAX_AGE).contains(&now.since(at)))
}

/// Whether the values of this quota still hold.
pub fn is_current(provider: &Object, row: &Object, snapshot: &Object, now: Stamp) -> bool {
    is_usable(provider, snapshot, now)
        && captured(provider, None).is_none_or(|at| now.since(at) >= 0.0)
        && !row.field("stale").is_true()
        && !row.field("estimated").is_true()
        && captured(provider, Some(row)).is_some_and(|at| (0.0..=MAX_AGE).contains(&now.since(at)))
        && time(row.field("resets_at")).is_none_or(|end| end.since(now) > 0.0)
}

pub struct Reading<'a> {
    pub provider: &'a Object,
    pub window: Option<&'a Object>,
    used: Option<f64>,
    is_current: bool,
}

impl<'a> Reading<'a> {
    pub fn of(provider: &'a Object, snapshot: &Object, settings: &Object, now: Stamp) -> Self {
        let window = shown_windows(provider, settings).into_iter().min_by_key(|window| {
            let is_session = window.text("kind") == Some("session");
            (!is_session, providers::pool_of(window) != "main")
        });
        let used = window.filter(|_| is_usable(provider, snapshot, now));
        let used = used.and_then(|window| plain_number(window.field("used_percent")));
        let is_current = window.is_some_and(|window| is_current(provider, window, snapshot, now));
        Self { provider, window, used: used.map(|used| used.clamp(0.0, 100.0)), is_current }
    }

    fn needs_sign_in(&self) -> bool {
        self.provider.text("state") == Some("AUTH_REQUIRED")
    }

    /// The percentage, unless it is unknown or too old.
    pub fn current(&self) -> Option<f64> {
        self.used.filter(|_| self.is_current)
    }

    fn line(&self, settings: &Object, now: Stamp) -> String {
        let name = self.provider.text("label").or(self.provider.text("id")).unwrap_or("Provider");
        let name: String = name.chars().filter(|part| !part.is_control()).take(40).collect();
        let (Some(percent), Some(window)) = (self.current(), self.window) else { return format!("{name} ?") };
        let mut line = format!("{name} {}%", percent.round());
        if let Some(reset) = window.text("resets_at").and_then(Stamp::parse).and_then(Stamp::local) {
            line.push_str(&format!(" · resets {:02}:{:02}", reset.hour(), reset.minute_of_day() % 60));
        }
        let shows_forecast = settings.field("showForecast") != &Value::Bool(false);
        match shows_forecast.then(|| model::minutes_to_limit(self.provider, window, now)).flatten() {
            Some(minutes @ 0..60) => line.push_str(&format!(" · limit ~{minutes}m")),
            Some(minutes) => line.push_str(&format!(" · limit ~{}h{}m", minutes / 60, minutes % 60)),
            None => {}
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quotacore::json::parse;

    const NOW: &str = "2026-10-31T18:42:00+00:00";

    fn object(text: &str) -> Object {
        parse(text).unwrap().as_object().unwrap().clone()
    }

    fn at(settings: &str, now: &str) -> Readout {
        let snapshot = object(
            r#"{"generated_at":"2026-10-31T18:41:00+00:00","providers":[
            {"id":"claude","label":"Claude","state":"OK","captured_at":"2026-10-31T18:41:00+00:00","windows":[
              {"kind":"weekly","used_percent":90},{"kind":"session","used_percent":34}]},
            {"id":"codex","label":"Codex","state":"OK","captured_at":"2026-10-31T18:41:00+00:00","windows":[
              {"kind":"session","used_percent":77}]},
            {"id":"gemini","label":"Gemini","state":"AUTH_REQUIRED","windows":[]}]}"#,
        );
        Readout::of(&snapshot, &object(settings), Stamp::parse(now).unwrap())
    }

    #[test]
    fn the_highest_session_or_the_chosen_provider_is_shown() {
        assert_eq!(at("{}", NOW).percent, Some(77.0));
        assert_eq!(at(r#"{"tray":{"provider":"claude"}}"#, NOW).percent, Some(34.0));
        assert_eq!(at(r#"{"tray":{"provider":"gemini"}}"#, NOW).percent, Some(77.0));
        assert_eq!(at(r#"{"hiddenProviders":["codex"]}"#, NOW).tooltip, "Claude 34%\nGemini ?");
    }

    #[test]
    fn old_values_are_unknown() {
        let old = at("{}", "2026-10-31T18:52:00+00:00");
        assert_eq!((old.percent, old.tooltip.as_str()), (None, "Claude ?\nCodex ?\nGemini ?"));
    }
}
