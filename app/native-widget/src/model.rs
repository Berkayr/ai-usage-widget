//! What the widget shows, built from the snapshot and the desktop settings.
//! Texts and rules follow `app/src/themes`.

use quotacore::json::{Object, Value, parse};
use quotacore::time::Stamp;
use quotacore::value::{nonblank, plain_number, text};
use slint::{Color, ModelRc, SharedString, VecModel};

use crate::{Card, Row, Theme};

const THEME: &str = include_str!("../../src/themes/system/theme.json");
const NAMES: [(&str, &str, &str); 12] = [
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

fn color(text: &str) -> Option<Color> {
    let digits = text.strip_prefix('#').filter(|digits| digits.len() == 6 || digits.len() == 3)?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    let [_, r, g, b] = if digits.len() == 6 {
        value.to_be_bytes()
    } else {
        [0, (value >> 8) as u8 * 17, (value >> 4 & 15) as u8 * 17, (value & 15) as u8 * 17]
    };
    Some(Color::from_rgb_u8(r, g, b))
}

/// The chosen palette in its light or dark variant.
pub struct Palette(Object);

impl Palette {
    /// `prefers_dark` decides when the settings follow the desktop.
    pub fn of(settings: &Object, prefers_dark: bool) -> Self {
        let theme = parse(THEME).unwrap_or(Value::Null);
        let palettes = theme.field("palettes");
        let chosen = settings.text("palette").map(|name| palettes.field(name)).filter(|palette| palette.as_object().is_some());
        let palette = chosen.unwrap_or(palettes.field("default"));
        let is_dark = match settings.text("appearance") {
            Some("dark") => true,
            Some("light") => false,
            _ => prefers_dark,
        };
        let colors = if is_dark { palette } else { palette.field("light") };
        Self(colors.as_object().cloned().unwrap_or_default())
    }

    fn color(&self, name: &str) -> Color {
        self.0.text(name).and_then(color).unwrap_or_default()
    }

    fn edge(&self, index: usize) -> Color {
        let colors = self.0.field("providerColors").as_array().unwrap_or_default();
        colors.get(index % colors.len().max(1)).and_then(Value::as_str).and_then(color).unwrap_or_default()
    }

    pub fn apply(&self, theme: &Theme) {
        theme.set_widget(self.color("bgWidget"));
        theme.set_card(self.color("bgCard"));
        theme.set_track(self.color("bgTrackOff"));
        theme.set_text(self.color("textPrimary"));
        theme.set_secondary(self.color("textSecondary"));
        theme.set_muted(self.color("textMuted"));
        theme.set_border(self.color("border"));
        theme.set_normal(self.color("severityNormal"));
        theme.set_warning(self.color("severityWarning"));
        theme.set_danger(self.color("severityDanger"));
    }
}

/// The logo as one shape in its first plain color; gradients are left out.
fn logo(svg: &str, fallback: Color) -> (SharedString, Color) {
    let Ok(document) = roxmltree::Document::parse(svg) else { return Default::default() };
    // The first path of a gradient logo is its base shape; some logos put a white tile below it.
    let path = |node: &roxmltree::Node| node.has_tag_name("path") && node.attribute("fill") != Some("#fff");
    let paths = document.descendants().filter(path);
    let is_layered = svg.contains("Gradient");
    let shape: String = paths.take(if is_layered { 1 } else { usize::MAX }).filter_map(|node| node.attribute("d")).collect();
    let fill = document
        .descendants()
        .filter_map(|node| node.attribute("fill").or(node.attribute("stop-color")))
        .filter(|fill| *fill != "#fff")
        .find_map(color);
    (shape.into(), fill.unwrap_or(fallback))
}

fn time(value: &Value) -> Option<Stamp> {
    value.as_str().and_then(Stamp::parse)
}

fn duration(minutes: i64) -> String {
    if minutes < 1440 {
        format!("{}h {}m", minutes / 60, minutes % 60)
    } else {
        format!("{}d {}h", minutes / 1440, minutes % 1440 / 60)
    }
}

fn countdown(reset: Option<Stamp>, now: Stamp) -> String {
    match reset.map(|reset| reset.since(now)) {
        None => "RESET UNKNOWN".into(),
        Some(seconds) if seconds <= 0.0 => "Awaiting refresh".into(),
        Some(seconds) => duration((seconds / 60.0) as i64),
    }
}

/// `Gemini 4 Argon` and `Gemini Models` are shortened to what tells them apart.
fn short_group(group: &str) -> &str {
    let has = |at: Option<&str>, text: &str| at.is_some_and(|part| part.eq_ignore_ascii_case(text));
    let group = if has(group.get(..9), "Gemini 4 ") { &group[9..] } else { group };
    let end = group.len().saturating_sub(7);
    if has(group.get(end..), " models") { group[..end].trim() } else { group.trim() }
}

fn label(window: &Object) -> String {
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
fn minutes_to_limit(provider: &Object, window: &Object, now: Stamp) -> Option<i64> {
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
        value: used.map_or("—".into(), |used| format!("{estimate}{}%", used.round())).into(),
        used: used.unwrap_or(0.0) as f32,
        pace: pace.unwrap_or(-1.0) as f32,
        level: used.map_or(-1, |used| if used >= 80.0 { 2 } else { i32::from(used >= 50.0) }),
        limit: limit
            .map(|minutes| match minutes {
                0..60 => format!("Limit in ~{minutes}m"),
                _ => format!("Limit in ~{}", duration(minutes)),
            })
            .unwrap_or_default()
            .into(),
        limit_soon: limit.is_some_and(|minutes| minutes < 60),
        reset: countdown(time(window.field("resets_at")), now).into(),
    }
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
        ..Row::default()
    })
}

/// Why a card has no numbers, and what to do about it.
fn empty_state(provider: &Object, state: &str, has_data: bool) -> (SharedString, SharedString) {
    let title = match state {
        "NOT_INSTALLED" => "Setup required",
        "NO_SUBSCRIPTION" => "No subscription found",
        "AUTH_REQUIRED" if provider.text("auth") == Some("api-key") => "API key required",
        "AUTH_REQUIRED" => "Sign-in required",
        _ if has_data => return Default::default(),
        _ => "Quota unavailable",
    };
    let reason = ["message", "detail", "error"].iter().find_map(|key| nonblank(provider.field(key)));
    (title.into(), reason.unwrap_or("Check provider setup in Settings.").into())
}

pub fn cards(snapshot: &Object, settings: &Object, palette: &Palette, now: Stamp) -> ModelRc<Card> {
    let listed =
        |key: &str, id: &str| settings.field(key).as_array().unwrap_or_default().iter().any(|value| value.as_str() == Some(id));
    let order = settings.field("providerOrder").as_array().unwrap_or_default();
    let mut providers: Vec<&Object> = snapshot.field("providers").objects().collect();
    providers.retain(|provider| {
        provider.text("state") != Some("DISABLED") && !listed("hiddenProviders", provider.text("id").unwrap_or_default())
    });
    providers.sort_by_key(|provider| order.iter().position(|id| id == provider.field("id")).unwrap_or(usize::MAX));
    let shows_extra = settings.field("showExtraWindows").is_true();
    let cards = providers.into_iter().enumerate().map(|(index, provider)| {
        let id = provider.text("id").unwrap_or_default();
        let state = provider.text("state").unwrap_or("ERROR");
        let known = NAMES.iter().find(|(known, ..)| *known == id);
        let (logo, logo_color) = known.map(|(.., svg)| logo(svg, palette.color("textPrimary"))).unwrap_or_default();
        let windows =
            provider.field("windows").objects().filter(|window| shows_extra || !window.field("hidden_by_default").is_true());
        let mut rows: Vec<Row> = windows.map(|window| quota_row(provider, window, settings, now)).collect();
        rows.extend(provider.field("meters").objects().filter_map(balance_row));
        let (empty_title, empty_detail) = empty_state(provider, state, !rows.is_empty());
        let is_stale = provider.field("stale").is_true();
        Card {
            name: known.map_or_else(|| nonblank(provider.field("label")).unwrap_or(id), |(_, name, _)| name).into(),
            plan: nonblank(provider.field("plan")).unwrap_or_default().into(),
            badge: match state {
                "OK" if is_stale => "STALE".into(),
                "OK" => SharedString::new(),
                _ => state.replace('_', " ").into(),
            },
            logo,
            logo_color,
            edge: palette.edge(index),
            rows: ModelRc::new(VecModel::from(rows)),
            empty_title,
            empty_detail,
        }
    });
    ModelRc::new(VecModel::from(cards.collect::<Vec<_>>()))
}

pub fn status(snapshot: &Object) -> SharedString {
    let updated = Stamp::parse(&text(snapshot.field("generated_at"))).and_then(Stamp::local);
    updated.map_or("NO DATA YET".into(), |at| format!("SYNC {:02}:{:02}", at.hour(), at.minute_of_day() % 60)).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;

    fn sample() -> Object {
        parse(include_str!("../../src/sample-snapshot.json")).unwrap().as_object().unwrap().clone()
    }

    #[test]
    fn shows_the_sample_as_the_web_widget_does() {
        let now = Stamp::parse("2026-10-31T18:42:00+00:00").unwrap();
        let settings = Object::new();
        let cards = cards(&sample(), &settings, &Palette::of(&settings, false), now);
        let claude = cards.row_data(0).unwrap();
        assert_eq!((claude.name.as_str(), claude.plan.as_str(), claude.badge.as_str()), ("Claude", "Pro", ""));
        // The extra window is hidden by default.
        let rows: Vec<Row> = claude.rows.iter().collect();
        assert_eq!(rows.iter().map(|row| row.label.as_str()).collect::<Vec<_>>(), ["5-hour", "Weekly"]);
        assert_eq!(
            (rows[0].value.as_str(), rows[0].limit.as_str(), rows[0].reset.as_str()),
            ("34%", "Limit in ~1h 18m", "2h 40m")
        );
        assert_eq!((rows[1].level, rows[1].limit.as_str(), rows[1].reset.as_str()), (1, "", "1d 14h"));
        assert_eq!(cards.row_data(1).unwrap().badge, "STALE");
        assert_eq!(cards.row_data(3).unwrap().empty_title, "Setup required");
    }

    #[test]
    fn an_old_forecast_is_not_shown() {
        let now = Stamp::parse("2026-10-31T18:53:00+00:00").unwrap();
        let settings = Object::new();
        let card = cards(&sample(), &settings, &Palette::of(&settings, false), now).row_data(0).unwrap();
        let row = card.rows.row_data(0).unwrap();
        assert_eq!((row.limit.as_str(), row.pace), ("", -1.0));
    }

    #[test]
    fn every_logo_and_palette_color_is_readable() {
        for (id, _, svg) in NAMES {
            assert!(!logo(svg, Color::default()).0.is_empty(), "{id}");
        }
        for appearance in ["light", "dark"] {
            let palette = Palette::of(&Object::new().with("appearance", appearance), appearance == "light");
            assert_ne!(palette.color("bgWidget"), Color::default());
            assert_ne!(palette.edge(4), Color::default());
        }
    }
}
