//! What the popup of the tray icon shows. Follows `tray-popup.js`.

use std::fmt::Write;

use quotacore::json::{Object, Value};
use quotacore::time::{Day, Stamp};
use quotacore::value::{nonblank, plain_number};
use slint::{ModelRc, SharedString, VecModel};

use crate::look::Look;
use crate::model::{self, NAMES};
use crate::readout::{self, Reading};
use crate::{PopupRow, PopupView, Shape, limits, logo, service};

/// Days in the token chart.
const DAYS: usize = 14;

pub fn view(snapshot: &Object, settings: &Object, selected: &str, look: &Look, now: Stamp) -> PopupView {
    let providers = readout::options(snapshot, settings);
    let readings: Vec<Reading> = providers.iter().map(|provider| Reading::of(provider, snapshot, settings, now)).collect();
    let chosen = readings.iter().find(|reading| reading.provider.text("id") == Some(selected));
    let Some(main) = chosen.or_else(|| readout::main(&readings, settings)) else {
        return PopupView { heading: "AI Usage".into(), age: "Usage unavailable".into(), ..PopupView::default() };
    };
    let used = main.current();
    let shows_forecast = used.is_some() && settings.field("showForecast") != &Value::Bool(false);
    let limit = main.window.filter(|_| shows_forecast);
    let limit = limit.and_then(|window| model::minutes_to_limit(main.provider, window, now));
    let reset = main.window.and_then(|window| model::time(window.field("resets_at")));
    let view = View { snapshot, settings, look, now };
    let others = readings.iter().filter(|reading| !std::ptr::eq(*reading, main));
    PopupView {
        has_data: true,
        heading: name(main.provider),
        plan: nonblank(main.provider.field("plan")).unwrap_or_default().into(),
        logo: logo_of(main.provider, look),
        value: percent(used),
        level: model::level(used),
        service: service::badge(main.provider, settings, now),
        ring: used.map(ring).unwrap_or_default().into(),
        title: match main.window {
            Some(window) if window.text("kind") != Some("session") => model::label(window).into(),
            _ => "Current session".into(),
        },
        left: left(reset, now).into(),
        at: at(reset, now).into(),
        limit: limit.map(model::limit_text).unwrap_or_default().into(),
        limits: rows(view.limits(main)),
        others: rows(others.map(|reading| view.other(reading)).collect()),
        history: if settings.field("historyEnabled") == &Value::Bool(false) {
            SharedString::new()
        } else {
            history(main.provider.field("history"), now).into()
        },
        age: view.age(main.provider, main.window).into(),
    }
}

struct View<'a> {
    snapshot: &'a Object,
    settings: &'a Object,
    look: &'a Look,
    now: Stamp,
}

impl View<'_> {
    /// The quotas and balances of the main provider besides its main quota.
    fn limits(&self, main: &Reading) -> Vec<PopupRow> {
        let provider = main.provider;
        let row = |row: &Object, label: SharedString, used: Option<f64>, detail: String| {
            let is_current = readout::is_current(provider, row, self.snapshot, self.now);
            let used = used.filter(|_| is_current).map(|used| used.clamp(0.0, 100.0));
            PopupRow {
                label,
                value: percent(used),
                used: used.unwrap_or(-1.0) as f32,
                level: model::level(used),
                detail: if is_current { detail } else { self.age(provider, Some(row)) }.into(),
                ..PopupRow::default()
            }
        };
        let windows = readout::shown_windows(provider, self.settings).into_iter();
        let windows = windows.filter(|window| !main.window.is_some_and(|own| std::ptr::eq(own, *window)));
        let windows = windows.map(|window| {
            let reset = model::time(window.field("resets_at"));
            let detail = match at(reset, self.now) {
                at if !at.is_empty() && self.settings.field("localResetTime").is_true() => at,
                _ => left(reset, self.now),
            };
            row(window, model::label(window).into(), plain_number(window.field("used_percent")), detail)
        });
        let balances = limits::balances(provider, self.settings).into_iter().map(|meter| {
            let number = |key: &str| plain_number(meter.field(key));
            let unit = meter.text("unit").unwrap_or_default();
            let share = match (number("used"), number("limit")) {
                (Some(used), Some(limit)) if limit > 0.0 => Some(used * 100.0 / limit),
                (used, _) => used.filter(|_| unit == "%"),
            };
            let detail = number("remaining").map(|left| format!("{} remaining", limits::amount(left, unit))).unwrap_or_default();
            row(&meter, nonblank(meter.field("label")).unwrap_or("Balance").into(), share, detail)
        });
        windows.chain(balances).collect()
    }

    fn other(&self, reading: &Reading) -> PopupRow {
        let reset = reading.window.and_then(|window| model::time(window.field("resets_at")));
        let is_cached =
            !reading.window.is_some_and(|window| readout::is_current(reading.provider, window, self.snapshot, self.now));
        let detail = match at(reset, self.now) {
            _ if is_cached => self.age(reading.provider, reading.window),
            at if at.is_empty() => left(reset, self.now),
            at => at,
        };
        PopupRow {
            id: reading.provider.text("id").unwrap_or_default().into(),
            label: name(reading.provider),
            logo: logo_of(reading.provider, self.look),
            value: percent(reading.current()),
            used: -1.0,
            level: model::level(reading.current()),
            detail: detail.into(),
            service: service::badge(reading.provider, self.settings, self.now),
        }
    }

    /// How old a value is, or why there is none.
    fn age(&self, provider: &Object, row: Option<&Object>) -> String {
        match provider.text("state") {
            Some("OK" | "STALE") => {}
            Some("AUTH_REQUIRED") => return "Sign-in needed".into(),
            Some("RATE_LIMITED") => return "Rate limited".into(),
            Some("NO_SUBSCRIPTION") => return "No subscription".into(),
            Some("SCHEMA_CHANGED") => return "Provider response changed".into(),
            _ => return "Usage unavailable".into(),
        }
        let Some(captured) = readout::captured(provider, row) else { return "Cached".into() };
        let nothing = Object::new();
        if readout::is_current(provider, row.unwrap_or(&nothing), self.snapshot, self.now)
            && let Some(local) = captured.local()
        {
            return format!("Live · {:02}:{:02}", local.hour(), local.minute_of_day() % 60);
        }
        match (self.now.since(captured) / 60.0).floor() as i64 {
            ..0 => "Cached".into(),
            0 => "Cached · just now".into(),
            minutes @ 1..60 => format!("Cached · {minutes}m ago"),
            minutes => format!("Cached · {}h ago", minutes / 60),
        }
    }
}

fn rows(rows: Vec<PopupRow>) -> ModelRc<PopupRow> {
    ModelRc::new(VecModel::from(rows))
}

fn name(provider: &Object) -> SharedString {
    provider.text("label").or(provider.text("id")).unwrap_or("Provider").into()
}

fn logo_of(provider: &Object, look: &Look) -> ModelRc<Shape> {
    let known = NAMES.iter().find(|(id, ..)| provider.text("id") == Some(id));
    known.map(|(_, _, svg)| logo::shapes(svg, look.text())).unwrap_or_default()
}

fn percent(used: Option<f64>) -> SharedString {
    used.map_or("—".into(), |used| format!("{}%", used.round())).into()
}

fn left(reset: Option<Stamp>, now: Stamp) -> String {
    match reset {
        None => "Reset time unavailable".into(),
        Some(reset) if reset.since(now) <= 0.0 => "Awaiting refresh".into(),
        reset => format!("{} left", model::countdown(reset, now)),
    }
}

fn at(reset: Option<Stamp>, now: Stamp) -> String {
    let reset = reset.filter(|reset| reset.since(now) > 0.0);
    reset.map(|reset| format!("Resets at {}", model::clock(reset, now))).unwrap_or_default()
}

/// An arc from the top of a circle with radius 36 in a box of 84.
fn ring(used: f64) -> String {
    // A full circle has no direction, so it stops just before the end.
    let angle = used.clamp(0.0, 99.99) / 100.0 * std::f64::consts::TAU;
    let (x, y) = (42.0 + 36.0 * angle.sin(), 42.0 - 36.0 * angle.cos());
    format!("M 42 6 A 36 36 0 {} 1 {x:.3} {y:.3}", u8::from(used > 50.0))
}

/// Tokens of the last days as a line in a box of 264 × 34; a day without data interrupts it.
fn history(history: &Value, now: Stamp) -> String {
    let Some(today) = now.local().map(Stamp::day) else { return String::new() };
    let is_partial = history.text("scope") == Some("account") || history.field("missing_days_unknown").is_true();
    let days: Vec<Option<Option<f64>>> = (0..DAYS as i64)
        .map(|index| {
            let date = Day(today.0 - DAYS as i64 + 1 + index).iso();
            let entry = history.field("daily").objects().find(|entry| entry.text("date") == Some(&date));
            entry.map(|entry| plain_number(entry.field("tokens")))
        })
        .collect();
    if !days.iter().flatten().any(Option::is_some) {
        return String::new();
    }
    let highest = days.iter().flatten().flatten().fold(1.0, |highest: f64, tokens| highest.max(*tokens));
    let mut path = String::new();
    let mut is_drawing = false;
    for (index, day) in days.iter().enumerate() {
        let Some(tokens) = day.unwrap_or((!is_partial).then_some(0.0)) else {
            is_drawing = false;
            continue;
        };
        let (x, y) = (index * 20 + 2, 30.0 - 26.0 * tokens / highest);
        // The short line makes a day on its own visible.
        let written = match is_drawing {
            true => write!(path, "L {x} {y:.2} "),
            false => write!(path, "M {x} {y:.2} L {x}.01 {y:.2} "),
        };
        debug_assert!(written.is_ok(), "writing to a string cannot fail");
        is_drawing = true;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use quotacore::json::parse;
    use slint::Model;

    use crate::desktop::Desktop;

    fn object(text: &str) -> Object {
        parse(text).unwrap().as_object().unwrap().clone()
    }

    #[test]
    fn the_popup_shows_one_provider_and_lists_the_others() {
        let now = Stamp::parse("2026-10-31T18:42:00+00:00").unwrap();
        let mut snapshot = object(include_str!("../../src/sample-snapshot.json"));
        if let Some(Value::Array(providers)) = snapshot.get_mut("providers") {
            for provider in providers {
                *provider = provider.as_object().unwrap().clone().with("captured_at", "2026-10-31T18:41:00+00:00").into();
            }
        }
        let settings = object(r#"{"tray":{"provider":"claude"}}"#);
        let look = Look::solid(&settings, &Desktop::default());
        let popup = view(&snapshot, &settings, "", &look, now);
        assert_eq!((popup.heading.as_str(), popup.value.as_str()), ("Claude Code", "34%"));
        assert_eq!((popup.left.as_str(), popup.limit.as_str()), ("2h 40m left", "Limit in ~1h 18m"));
        assert!(popup.age.starts_with("Live · ") && popup.history.starts_with("M 2 "));
        assert_eq!(popup.limits.row_data(0).unwrap().value, "61%");
        let codex = popup.others.row_data(0).unwrap();
        assert_eq!((codex.id.as_str(), codex.value.as_str()), ("codex", "—"));
        assert_eq!(view(&snapshot, &settings, "gemini", &look, now).age, "Rate limited");
        assert!(!view(&Object::new(), &settings, "", &look, now).has_data);
    }

    #[test]
    fn the_popup_lists_the_balances_that_the_settings_show() {
        let now = Stamp::parse("2026-10-31T18:42:00+00:00").unwrap();
        let snapshot = object(
            r#"{"generated_at":"2026-10-31T18:41:00+00:00","providers":[{"id":"openrouter","label":"OpenRouter",
            "state":"OK","captured_at":"2026-10-31T18:41:00+00:00","windows":[],"meters":[
            {"id":"balance","label":"Balance","unit":"USD","remaining":12.3046},
            {"id":"bonus","label":"Bonus","unit":"USD","remaining":5,"hidden_by_default":true},
            {"id":"team","label":"Team","unit":"USD","remaining":7,"pool":{"id":"team","label":"Team"}}]}]}"#,
        );
        let limits = |settings: &str| {
            let settings = object(settings);
            let look = Look::solid(&settings, &Desktop::default());
            let rows = view(&snapshot, &settings, "", &look, now).limits;
            rows.iter().map(|row| format!("{}: {}", row.label, row.detail)).collect::<Vec<_>>()
        };
        let (balance, bonus, team) = ("Balance: 12.3 USD remaining", "Bonus: 5 USD remaining", "Team: 7 USD remaining");
        assert_eq!(limits("{}"), [balance]);
        assert_eq!(limits(r#"{"limitVisibility":{"openrouter/main":false}}"#), [""; 0]);
        assert_eq!(limits(r#"{"limitVisibility":{"openrouter/team":true}}"#), [balance, team]);
        assert_eq!(limits(r#"{"showExtraWindows":true}"#), [balance, bonus, team]);
        assert_eq!(limits(r#"{"showExtraWindows":true,"hiddenProviders":["openrouter~team"]}"#), [balance, bonus]);
    }
}
