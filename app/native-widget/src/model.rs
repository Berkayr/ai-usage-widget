//! What the widget shows, built from the snapshot and the desktop settings.
//! Texts and rules follow `app/src/themes`.

use quotacore::json::{Object, Value};
use quotacore::time::Stamp;
use quotacore::value::{nonblank, plain_number, text};
use slint::{ModelRc, SharedString, VecModel};

use crate::look::Look;
use crate::providers::base_id;
use crate::{Card, Row, limits, logo, service};

pub const NAMES: [(&str, &str, &str); 12] = [
    ("claude", "Claude", include_str!("../../src/icons/providers/claude.svg")),
    ("codex", "Codex", include_str!("../../src/icons/providers/codex.svg")),
    ("gemini", "Gemini", include_str!("../../src/icons/providers/gemini.svg")),
    ("copilot", "Copilot", include_str!("../../src/icons/providers/copilot.svg")),
    ("openrouter", "OpenRouter", include_str!("../../src/icons/providers/openrouter.svg")),
    ("deepseek", "DeepSeek", include_str!("../../src/icons/providers/deepseek.svg")),
    ("jetbrains", "JetBrains", include_str!("../../src/icons/providers/jetbrains.svg")),
    ("zai", "Z.ai", include_str!("../../src/icons/providers/zai.svg")),
    ("moonshot", "Kimi", include_str!("../../src/icons/providers/moonshot.svg")),
    ("siliconflow", "SiliconFlow", include_str!("../../src/icons/providers/siliconflow.svg")),
    ("openai_admin", "OpenAI API", include_str!("../../src/icons/providers/openai_admin.svg")),
    ("anthropic_admin", "Anthropic API", include_str!("../../src/icons/providers/anthropic_admin.svg")),
];

pub fn time(value: &Value) -> Option<Stamp> {
    value.as_str().and_then(Stamp::parse)
}

pub fn duration(minutes: i64) -> String {
    if minutes < 1440 {
        format!("{}h {}m", minutes / 60, minutes % 60)
    } else {
        format!("{}d {}h", minutes / 1440, minutes % 1440 / 60)
    }
}

pub fn countdown(reset: Option<Stamp>, now: Stamp) -> String {
    match reset.map(|reset| reset.since(now)) {
        None => "RESET UNKNOWN".into(),
        Some(seconds) if seconds <= 0.0 => "Awaiting refresh".into(),
        Some(seconds) => duration((seconds / 60.0) as i64),
    }
}

/// The time of a reset on this computer's clock, with the day unless it is today.
pub fn clock(reset: Stamp, now: Stamp) -> String {
    const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (Some(reset), Some(now)) = (reset.local(), now.local()) else { return countdown(Some(reset), now) };
    let time = format!("{:02}:{:02}", reset.hour(), reset.minute_of_day() % 60);
    let (_, month, day) = reset.day().civil();
    match reset.day().0 - now.day().0 {
        0 => time,
        // A weekday alone is ambiguous once it can also mean today.
        1..=6 => format!("{} {time}", DAYS[reset.day().weekday().rem_euclid(7) as usize]),
        _ => format!("{} {day} {time}", MONTHS[(month - 1).rem_euclid(12) as usize]),
    }
}

/// Percentage points ahead of or behind an even pace.
fn pace_delta(provider: &Object, window: &Object, now: Stamp) -> String {
    let delta = fresh_forecast(provider, window, now).and_then(|forecast| plain_number(forecast.field("pace_delta")));
    match delta.map(f64::round).filter(|delta| *delta != 0.0 && delta.abs() <= 100.0) {
        Some(delta) => format!("{}{}%", if delta > 0.0 { "+" } else { "-" }, delta.abs()),
        None => String::new(),
    }
}

/// `Gemini 4 Argon` and `Gemini Models` are shortened to what tells them apart.
fn short_group(group: &str) -> &str {
    let has = |at: Option<&str>, text: &str| at.is_some_and(|part| part.eq_ignore_ascii_case(text));
    let group = if has(group.get(..9), "Gemini 4 ") { &group[9..] } else { group };
    let end = group.len().saturating_sub(7);
    if has(group.get(end..), " models") { group[..end].trim() } else { group.trim() }
}

pub fn label(window: &Object) -> String {
    let raw = ["label", "id"].iter().find_map(|key| window.text(key).filter(|text| !text.is_empty())).unwrap_or("Quota");
    let pool = window.field("pool");
    let is_pooled = pool.text("id").is_some_and(|id| id != "main");
    let kind = window.text("kind").unwrap_or_default().to_lowercase();
    let label = match kind.as_str() {
        _ if is_pooled && raw.contains(" · ") => raw,
        "session" => "5-hour",
        "weekly" => "Weekly",
        _ => raw,
    };
    if let Some((group, name)) = label.split_once(" · ") {
        let name = match name.to_lowercase().as_str() {
            "weekly" | "week" => "Weekly",
            "5h" | "session" | "5-hour" => "5-hour",
            _ => name,
        };
        return format!("{} · {name}", short_group(group));
    }
    match pool.text("label").filter(|group| is_pooled && !raw.to_lowercase().contains(&group.to_lowercase())) {
        Some(group) => format!("{} · {label}", short_group(group)),
        None => label.into(),
    }
}

/// Minutes until the limit at the current pace, when that comes before the reset.
pub fn minutes_to_limit(provider: &Object, window: &Object, now: Stamp) -> Option<i64> {
    let forecast = fresh_forecast(provider, window, now)?;
    let exhausts = time(forecast.field("exhausts_at"))?;
    let is_before_reset = exhausts.since(time(window.field("resets_at"))?) < 0.0;
    (is_before_reset && !forecast.field("will_last").is_true() && plain_number(forecast.field("minutes_to_limit"))? >= 0.0)
        .then(|| (exhausts.since(now).max(0.0) / 60.0).round() as i64)
}

fn fresh_forecast<'a>(provider: &'a Object, window: &'a Object, now: Stamp) -> Option<&'a Object> {
    let used = plain_number(window.field("used_percent"))?;
    let is_measured =
        provider.text("state") == Some("OK") && !["stale", "estimated"].iter().any(|key| window.field(key).is_true());
    let is_open = used > 0.0 && used < 100.0 && time(window.field("resets_at"))?.since(now) > 0.0;
    let forecast = window.field("forecast").as_object()?;
    let sources = [
        forecast.field("computed_at"),
        window.field("captured_at"),
        provider.field("captured_at"),
        provider.field("last_success_at"),
    ];
    let age = sources.into_iter().find(|value| !value.is_null()).map(|value| time(value).map(|at| now.since(at)));
    let is_fresh = age.is_none_or(|age| age.is_some_and(|age| (0.0..=600.0).contains(&age)));
    (is_measured && !provider.field("stale").is_true() && is_open && is_fresh).then_some(forecast)
}

pub fn limit_text(minutes: i64) -> String {
    match minutes {
        0..60 => format!("Limit in ~{minutes}m"),
        _ => format!("Limit in ~{}", duration(minutes)),
    }
}

/// 0 is normal, 1 a warning, 2 danger; -1 is unknown.
pub fn level(used: Option<f64>) -> i32 {
    used.map_or(-1, |used| if used >= 80.0 { 2 } else { i32::from(used >= 50.0) })
}

fn quota_row(provider: &Object, window: &Object, settings: &Object, now: Stamp) -> Row {
    let used = plain_number(window.field("used_percent")).map(|used| used.clamp(0.0, 100.0));
    let shown = |key: &str| settings.field(key) != &Value::Bool(false);
    let limit = shown("showForecast").then(|| minutes_to_limit(provider, window, now)).flatten();
    let pace = fresh_forecast(provider, window, now)
        .filter(|_| shown("showPaceMarker"))
        .and_then(|forecast| plain_number(forecast.field("pace_expected")))
        .filter(|pace| (0.0..=100.0).contains(pace));
    let estimate = if window.field("estimated").is_true() { "~" } else { "" };
    Row {
        label: label(window).into(),
        delta: if settings.field("showPaceDelta").is_true() { pace_delta(provider, window, now) } else { String::new() }.into(),
        value: used.map_or("—".into(), |used| format!("{estimate}{}%", used.round())).into(),
        used: used.unwrap_or(0.0) as f32,
        pace: pace.unwrap_or(-1.0) as f32,
        level: level(used),
        limit: limit.map(limit_text).unwrap_or_default().into(),
        limit_soon: limit.is_some_and(|minutes| minutes < 60),
        reset: match time(window.field("resets_at")) {
            Some(reset) if settings.field("localResetTime").is_true() && reset.since(now) > 0.0 => clock(reset, now),
            reset => countdown(reset, now),
        }
        .into(),
        is_balance: false,
    }
}

/// The windows as rings from the outside in, the session first.
fn rings(provider: &Object, settings: &Object, now: Stamp) -> Vec<Row> {
    let mut windows: Vec<&Object> = provider.field("windows").objects().collect();
    windows.sort_by_key(|window| match window.text("kind") {
        Some("session") => 0,
        Some("weekly") => 1,
        _ => 2,
    });
    windows.into_iter().take(4).map(|window| quota_row(provider, window, settings, now)).collect()
}

fn balance_row(meter: &Object) -> Option<Row> {
    let (key, amount) = ["remaining", "used", "limit"].iter().find_map(|key| Some((*key, plain_number(meter.field(key))?)))?;
    let unit = meter.text("unit").unwrap_or_default();
    let value = if unit == "USD" { format!("${amount:.2}") } else { format!("{amount} {unit}") };
    Some(Row {
        label: nonblank(meter.field("label")).unwrap_or("Balance").into(),
        value: if key == "remaining" { value } else { format!("{value} {key}") }.into(),
        used: -1.0,
        pace: -1.0,
        is_balance: true,
        ..Row::default()
    })
}

/// How to set up each provider, as in `provider-state.js`.
fn setup_hint(id: &str) -> &'static str {
    match id {
        "claude" => "Install Claude Code and sign in.",
        "codex" => "Install and sign in through the Codex CLI.",
        "gemini" => "Sign in through Antigravity (agy), then refresh Gemini quota.",
        "copilot" => "Install GitHub CLI, run gh auth login --hostname github.com, and ensure the account has Copilot access.",
        "openrouter" => "Configure OPENROUTER_API_KEY or openrouter in local secrets.json.",
        "deepseek" => "Configure DEEPSEEK_API_KEY or deepseek in local secrets.json.",
        "jetbrains" => "Open JetBrains AI in your IDE to update its local quota cache.",
        "zai" => "Configure ZAI_API_KEY or zai in local secrets.json.",
        "moonshot" => "Configure MOONSHOT_API_KEY or moonshot in local secrets.json.",
        "siliconflow" => "Configure SILICONFLOW_API_KEY or siliconflow in local secrets.json.",
        "openai_admin" => "Configure an OpenAI organization administrator key (OPENAI_ADMIN_KEY).",
        "anthropic_admin" => "Configure an Anthropic administrator key (ANTHROPIC_ADMIN_KEY).",
        _ => "Check provider setup in Settings.",
    }
}

/// Why a card has no numbers, and what to do about it.
fn empty_state(provider: &Object, state: &str, has_data: bool) -> (SharedString, SharedString) {
    let hint = setup_hint(base_id(provider));
    let title = match state {
        "NOT_INSTALLED" => "Setup required",
        "NO_SUBSCRIPTION" => "No subscription found",
        "AUTH_REQUIRED" if provider.text("auth") == Some("api-key") => "API key required",
        "AUTH_REQUIRED" => "Sign-in required",
        _ if has_data => return Default::default(),
        _ => {
            let reason = ["message", "detail", "error"].iter().find_map(|key| nonblank(provider.field(key)));
            return ("Quota unavailable".into(), reason.unwrap_or(hint).into());
        }
    };
    (title.into(), hint.into())
}

/// Decides its color, and its dashes without colors.
pub fn place(provider: &Object) -> Option<usize> {
    NAMES.iter().position(|(known, ..)| *known == base_id(provider))
}

pub fn cards(providers: &[Object], settings: &Object, look: &Look, now: Stamp) -> Vec<Card> {
    let cards = providers.iter().enumerate().map(|(index, provider)| {
        let state = provider.text("state").unwrap_or("ERROR");
        let place = place(provider);
        let (known, logo) = place.map(|place| (NAMES[place].1, NAMES[place].2)).unzip();
        // A separate pool is named after the pool.
        let known = known.filter(|_| provider.field("base_id").is_null());
        let windows = provider.field("windows").objects();
        let mut rows: Vec<Row> = windows.map(|window| quota_row(provider, window, settings, now)).collect();
        rows.extend(provider.field("meters").objects().filter_map(balance_row));
        let (empty_title, empty_detail) = empty_state(provider, state, !rows.is_empty());
        let is_stale = provider.field("stale").is_true();
        let credits = limits::credits(provider, settings, now);
        Card {
            name: known.or(nonblank(provider.field("label"))).or(provider.text("id")).unwrap_or("Provider").into(),
            plan: nonblank(provider.field("plan")).unwrap_or_default().into(),
            badge: match state {
                "OK" if is_stale => "STALE".into(),
                "OK" => SharedString::new(),
                _ => state.replace('_', " ").into(),
            },
            credits: credits.pill.into(),
            credit_line: credits.line.into(),
            credit_level: credits.level,
            service: service::badge(provider, settings, now),
            logo: logo.map(|svg| logo::shapes(svg, look.text())).unwrap_or_default(),
            edge: look.edge(place.unwrap_or(index)),
            tint: look.tint(place.unwrap_or(index)),
            is_stale,
            rows: ModelRc::new(VecModel::from(rows)),
            rings: ModelRc::new(VecModel::from(rings(provider, settings, now))),
            empty_title,
            empty_detail,
            id: provider.text("id").unwrap_or_default().into(),
            weight: 1.0,
            ..Card::default()
        }
    });
    cards.collect()
}

pub fn status(snapshot: &Object, is_refresh_failed: bool) -> SharedString {
    if is_refresh_failed {
        return "SYNC FAILED".into();
    }
    let updated = Stamp::parse(&text(snapshot.field("generated_at"))).and_then(Stamp::local);
    updated.map_or("NO DATA YET".into(), |at| format!("SYNC {:02}:{:02}", at.hour(), at.minute_of_day() % 60)).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::Desktop;
    use crate::providers::shown;
    use quotacore::json::parse;
    use slint::Model;

    fn sample() -> Object {
        parse(include_str!("../../src/sample-snapshot.json")).unwrap().as_object().unwrap().clone()
    }

    #[test]
    fn a_failed_refresh_is_not_shown_as_a_sync() {
        assert!(status(&sample(), false).starts_with("SYNC "));
        assert_eq!(status(&Object::new(), false), "NO DATA YET");
        assert_eq!(status(&sample(), true), "SYNC FAILED");
    }

    #[test]
    fn shows_the_sample_as_the_web_widget_does() {
        let now = Stamp::parse("2026-10-31T18:42:00+00:00").unwrap();
        let settings = Object::new();
        let cards = cards(&shown(&sample(), &settings, now), &settings, &Look::of(&settings, &Desktop::default()), now);
        let claude = &cards[0];
        assert_eq!((claude.name.as_str(), claude.plan.as_str(), claude.badge.as_str()), ("Claude", "Pro", ""));
        // The extra window is hidden by default.
        let rows: Vec<Row> = claude.rows.iter().collect();
        assert_eq!(rows.iter().map(|row| row.label.as_str()).collect::<Vec<_>>(), ["5-hour", "Weekly"]);
        assert_eq!(
            (rows[0].value.as_str(), rows[0].limit.as_str(), rows[0].reset.as_str()),
            ("34%", "Limit in ~1h 18m", "2h 40m")
        );
        assert_eq!((rows[1].level, rows[1].limit.as_str(), rows[1].reset.as_str()), (1, "", "1d 14h"));
        assert_eq!(cards[1].badge, "STALE");
        let gemini = cards.iter().find(|card| card.name == "Gemini").unwrap();
        let labels = |rows: &ModelRc<Row>| rows.iter().map(|row| row.label.to_string()).collect::<Vec<_>>();
        assert_eq!(
            (labels(&gemini.rows), labels(&gemini.rings)),
            (vec!["Weekly".into(), "5-hour".into()], vec!["5-hour".into(), "Weekly".into()])
        );
        let deepseek = cards.iter().find(|card| card.name == "DeepSeek").unwrap();
        assert_eq!(deepseek.empty_title, "Sign-in required");
    }

    #[test]
    fn a_reset_can_be_shown_as_a_time() {
        let at = |text| Stamp::parse(text).unwrap();
        // The local time zone is unknown here, so only the form is checked.
        let shape = |text: String| text.chars().map(|part| if part.is_ascii_digit() { '0' } else { part }).collect::<String>();
        assert!(shape(clock(at("2026-10-31T18:42:00+00:00"), at("2026-10-31T18:42:00+00:00"))).ends_with("00:00"));
        assert!(shape(clock(at("2026-11-20T12:00:00+00:00"), at("2026-10-31T12:00:00+00:00"))).starts_with("Nov 00 "));
    }

    #[test]
    fn an_old_forecast_is_not_shown() {
        let now = Stamp::parse("2026-10-31T18:53:00+00:00").unwrap();
        let settings = Object::new();
        let card =
            cards(&shown(&sample(), &settings, now), &settings, &Look::of(&settings, &Desktop::default()), now).swap_remove(0);
        let row = card.rows.row_data(0).unwrap();
        assert_eq!((row.limit.as_str(), row.pace), ("", -1.0));
    }
}
