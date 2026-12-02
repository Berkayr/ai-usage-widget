use chrono::{DateTime, Duration, Local, Utc};
use serde_json::Value;

use super::TrayStyle;
use crate::Settings;

pub(super) fn providers<'a>(snapshot: &'a Value, settings: &Settings) -> Vec<&'a Value> {
    let mut providers: Vec<_> = snapshot["providers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|provider| {
            let Some(id) = provider["id"].as_str().filter(|id| !id.trim().is_empty()) else {
                return false;
            };
            let Some(state) = provider["state"].as_str() else {
                return false;
            };
            provider["enabled"].as_bool() != Some(false)
                && !matches!(
                    state.to_ascii_uppercase().as_str(),
                    "DISABLED" | "NOT_INSTALLED"
                )
                && !settings.hidden_providers.iter().any(|hidden| hidden == id)
                && settings
                    .provider_preview
                    .as_ref()
                    .is_none_or(|ids| ids.iter().any(|item| item == id))
        })
        .collect();
    providers.sort_by_key(|provider| {
        settings
            .provider_order
            .iter()
            .position(|id| provider["id"].as_str() == Some(id.as_str()))
            .unwrap_or(usize::MAX)
    });
    providers
}

fn pool(window: &Value) -> &str {
    window["pool"]["id"]
        .as_str()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .unwrap_or("main")
}

pub(super) fn primary<'a>(provider: &'a Value, settings: &Settings) -> &'a Value {
    let windows = provider["windows"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let id = provider["id"].as_str().unwrap_or_default();
    let visible = |window: &&Value| {
        let pool = pool(window);
        let hidden = window["hidden_by_default"].as_bool() == Some(true);
        let visibility = settings
            .limit_visibility
            .get(&format!("{id}/{pool}"))
            .copied();
        if settings
            .hidden_providers
            .iter()
            .any(|item| item == &format!("{id}~{pool}"))
            || visibility == Some(false)
        {
            return false;
        }
        if pool == "main" {
            return !hidden || settings.show_extra_windows && !window["used_percent"].is_null();
        }
        !window["used_percent"].is_null()
            && (visibility == Some(true)
                || settings.show_extra_windows
                || windows.iter().any(|row| {
                    self::pool(row) == pool && row["hidden_by_default"].as_bool() != Some(true)
                }))
    };
    windows
        .iter()
        .filter(visible)
        .min_by_key(|window| match (pool(window), window["kind"].as_str()) {
            ("main", Some("session")) => 0,
            (_, Some("session")) => 1,
            ("main", _) => 2,
            _ => 3,
        })
        .unwrap_or(&Value::Null)
}

pub(super) fn timestamp(value: &Value) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value.as_str()?)
        .ok()
        .map(|time| time.to_utc())
}

const MAX_AGE: Duration = Duration::minutes(10);

fn snapshot_usable(provider: &Value, snapshot: &Value, now: DateTime<Utc>) -> bool {
    provider["state"]
        .as_str()
        .is_some_and(|state| state.eq_ignore_ascii_case("OK"))
        && provider["stale"].as_bool() != Some(true)
        && timestamp(&snapshot["generated_at"])
            .is_none_or(|time| time <= now && now - time <= MAX_AGE)
}

fn previous_usage(
    provider: &Value,
    window: &Value,
    snapshot: &Value,
    now: DateTime<Utc>,
) -> Option<f64> {
    if !snapshot_usable(provider, snapshot, now) {
        return None;
    }
    window["used_percent"]
        .as_f64()
        .filter(|value| value.is_finite())
        .map(|value| value.clamp(0., 100.))
}

fn provider_capture(provider: &Value) -> Option<DateTime<Utc>> {
    timestamp(&provider["captured_at"]).or_else(|| timestamp(&provider["last_success_at"]))
}

fn row_capture(provider: &Value, window: &Value) -> Option<DateTime<Utc>> {
    match window.get("captured_at") {
        Some(stamp) => timestamp(stamp),
        None => provider_capture(provider),
    }
}

fn fresh_window(provider: &Value, window: &Value, snapshot: &Value, now: DateTime<Utc>) -> bool {
    !window.is_null()
        && snapshot_usable(provider, snapshot, now)
        && window["stale"] != true
        && window["estimated"] != true
        && provider_capture(provider).is_none_or(|captured| captured <= now)
        && row_capture(provider, window).is_some_and(|captured| captured <= now && now - captured <= MAX_AGE)
        && timestamp(&window["resets_at"]).is_none_or(|end| end > now)
}

pub(super) fn usage(
    provider: &Value,
    window: &Value,
    snapshot: &Value,
    now: DateTime<Utc>,
) -> Option<f64> {
    fresh_window(provider, window, snapshot, now)
        .then(|| previous_usage(provider, window, snapshot, now))
        .flatten()
}

pub(super) fn choice<'a>(
    options: &[&'a Value],
    settings: &Settings,
    snapshot: &Value,
    now: DateTime<Utc>,
) -> Option<&'a Value> {
    if let Some(selected) = options
        .iter()
        .find(|provider| provider["id"].as_str() == Some(settings.tray.provider.as_str())
            && !provider["state"].as_str().is_some_and(|state| state.eq_ignore_ascii_case("AUTH_REQUIRED")))
    {
        return Some(*selected);
    }
    options.iter().copied().rev().max_by(|a, b| {
        let score = |provider| {
            let window = primary(provider, settings);
            (
                fresh_window(provider, window, snapshot, now),
                previous_usage(provider, window, snapshot, now).unwrap_or(-1.),
            )
        };
        let (a_live, a_percent) = score(a);
        let (b_live, b_percent) = score(b);
        a_live
            .cmp(&b_live)
            .then_with(|| a_percent.total_cmp(&b_percent))
    })
}

fn limit_minutes(provider: &Value, window: &Value, now: DateTime<Utc>) -> Option<u64> {
    let forecast = &window["forecast"];
    let minutes = forecast["minutes_to_limit"].as_f64().filter(|m| *m >= 0. && m.is_finite())?;
    if forecast["will_last"] != false {
        return None;
    }
    let exhaustion = match forecast.get("exhausts_at") {
        Some(value) => timestamp(value)?,
        None => {
            let computed = timestamp(&forecast["computed_at"]).or_else(|| row_capture(provider, window))?;
            computed.checked_add_signed(Duration::try_milliseconds((minutes * 60_000.) as i64)?)?
        }
    };
    if timestamp(&window["resets_at"]).is_some_and(|reset| exhaustion >= reset) {
        return None;
    }
    Some(((exhaustion - now).num_milliseconds() as f64 / 60_000.).round().max(0.) as u64)
}

pub(super) fn tooltip(
    options: &[&Value],
    settings: &Settings,
    snapshot: &Value,
    now: DateTime<Utc>,
) -> String {
    if options.is_empty() {
        return "AI Usage · No provider readings".into();
    }
    options
        .iter()
        .map(|provider| {
            let window = primary(provider, settings);
            let name = provider["label"]
                .as_str()
                .or_else(|| provider["id"].as_str())
                .unwrap_or("Provider");
            let name: String = if settings.privacy.hide_account {
                let index = snapshot["providers"].as_array().and_then(|providers|
                    providers.iter().position(|candidate| std::ptr::eq(candidate, *provider)));
                crate::display_privacy::provider_label(provider, index.unwrap_or_default())
            } else {
                name.into()
            };
            let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
            let Some(percent) = usage(provider, window, snapshot, now) else {
                return format!("{name} ?");
            };
            let mut line = format!("{name} {}%", percent.round());
            if let Some(time) = timestamp(&window["resets_at"]) {
                line.push_str(&format!(
                    " · resets {}",
                    time.with_timezone(&Local).format("%H:%M")
                ));
            }
            if let Some(minutes) = settings.show_forecast.then(|| limit_minutes(provider, window, now)).flatten() {
                let unit = if minutes < 60 {
                    format!("{minutes}m")
                } else {
                    format!("{}h{}m", minutes / 60, minutes % 60)
                };
                line.push_str(&format!(" · limit ~{unit}"));
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

const GREY: [u8; 3] = [155, 159, 166];
const AMBER: [u8; 3] = [248, 193, 103];
const RED: [u8; 3] = [255, 132, 133];
const NEUTRAL: [u8; 3] = [238, 241, 245];
const BACKGROUND: [u8; 3] = [39, 43, 49];
const GLYPHS: [[u8; 5]; 11] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 2, 2, 2],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
    [7, 1, 3, 0, 2],
];

pub(super) fn icon(size: u32, percent: Option<f64>, style: TrayStyle) -> Vec<u8> {
    let color = match percent {
        None => GREY,
        Some(p) if p >= 80. => RED,
        Some(p) if p >= 50. => AMBER,
        Some(_) => NEUTRAL,
    };
    let center = size as f64 / 2.;
    let mut pixels = vec![0; (size * size * 4) as usize];
    let mut put = |x, y, color: [u8; 3], alpha| {
        let index = ((y * size + x) * 4) as usize;
        pixels[index..index + 4].copy_from_slice(&[color[0], color[1], color[2], alpha]);
    };
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = (x as f64 + 0.5 - center, y as f64 + 0.5 - center);
            let d = if style == TrayStyle::Percent {
                dx.abs().max(dy.abs())
            } else {
                dx.hypot(dy)
            };
            let alpha = ((center - d).clamp(0., 1.) * 255.) as u8;
            let fill = if let (TrayStyle::Ring, Some(percent)) = (style, percent) {
                let progress = dy.atan2(dx) / std::f64::consts::TAU + 0.25;
                if d > center * 0.66 && progress.rem_euclid(1.) < percent / 100. {
                    color
                } else if d > center * 0.66 {
                    [88, 95, 105]
                } else {
                    BACKGROUND
                }
            } else {
                BACKGROUND
            };
            put(x, y, fill, alpha);
        }
    }
    if style == TrayStyle::Percent || percent.is_none() {
        let digits = percent.map_or_else(|| "?".into(), |p| (p.round() as u32).to_string());
        let scale = (size / 16).max(1);
        let width = (4 * digits.len() as u32 - 1) * scale;
        for (index, digit) in digits.bytes().enumerate() {
            let glyph = if digit == b'?' {
                10
            } else {
                (digit - b'0') as usize
            };
            for y in 0..5 * scale {
                for x in 0..3 * scale {
                    if GLYPHS[glyph][(y / scale) as usize] & (4 >> (x / scale)) != 0 {
                        put(
                            (size - width) / 2 + index as u32 * 4 * scale + x,
                            (size - 5 * scale) / 2 + y,
                            color,
                            255,
                        );
                    }
                }
            }
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn icons_draw_both_styles_thresholds_and_unknown() {
        for size in [16, 32] {
            for style in [TrayStyle::Percent, TrayStyle::Ring] {
                for (value, color) in [
                    (None, GREY),
                    (Some(49.9), NEUTRAL),
                    (Some(50.), AMBER),
                    (Some(80.), RED),
                ] {
                    let pixels = icon(size, value, style);
                    assert_eq!(pixels.len(), (size * size * 4) as usize);
                    assert!(pixels
                        .chunks_exact(4)
                        .any(|p| p[0..3] == color && p[3] == 255));
                    assert_ne!(pixels, icon(size, Some(0.), style));
                }
            }
        }
    }

    #[test]
    fn tooltip_hides_account_identity_when_requested() {
        let now = timestamp(&serde_json::json!("2026-12-02T18:35:00Z")).unwrap();
        let email = "fictional-owner@example.invalid";
        let snapshot = serde_json::json!({"providers":[
            {"id":"claude","label":email,"account":{"email":email},"windows":[]}
        ]});
        let providers = [&snapshot["providers"][0]];
        let mut settings = Settings::default();
        assert!(tooltip(&providers, &settings, &snapshot, now).contains(email));
        settings.privacy.hide_account = true;
        let hidden = tooltip(&providers, &settings, &snapshot, now);
        assert!(hidden.contains("Account 1"));
        assert!(!hidden.contains(email));
    }

    #[test]
    fn auto_uses_visible_primary_and_tooltip_keeps_unknown() {
        let snapshot = json!({"generated_at":"2026-12-02T18:35:00Z","providers":[
            {"id":"claude","label":"Claude","state":"OK","captured_at":"2026-12-02T18:35:00Z","windows":[{"kind":"weekly","used_percent":99},{"kind":"session","used_percent":38,"resets_at":"2026-12-02T22:23:00Z","forecast":{"will_last":false,"minutes_to_limit":78}}]},
            {"id":"codex","label":"Codex","state":"OK","captured_at":"2026-12-02T18:35:00Z","windows":[{"kind":"session","used_percent":40}]},
            {"id":"gemini","state":"STALE","windows":[{"kind":"session","used_percent":90}]},
            {"id":"copilot","state":"DISABLED"}
        ]});
        let now = timestamp(&snapshot["generated_at"]).unwrap();
        let mut settings = Settings::default();
        let options = providers(&snapshot, &settings);
        assert_eq!(
            choice(&options, &settings, &snapshot, now).unwrap()["id"],
            "codex"
        );
        settings.tray.provider = "claude".into();
        assert_eq!(
            choice(&options, &settings, &snapshot, now).unwrap()["id"],
            "claude"
        );
        let tip = tooltip(&options, &settings, &snapshot, now);
        assert!(tip.starts_with("Claude 38% · resets "));
        assert!(tip.ends_with(" · limit ~1h18m\nCodex 40%\ngemini ?"));
        assert!(!tooltip(
            &options,
            &settings,
            &snapshot,
            now + chrono::Duration::minutes(11)
        )
        .contains('%'));
    }

    #[test]
    fn auto_prefers_fresh_claude_and_cached_gemini_has_unknown_usage() {
        let mut snapshot = json!({"generated_at":"2026-12-02T19:07:00Z","providers":[
            {"id":"gemini","label":"Gemini","state":"OK","stale":false,"captured_at":"2026-12-02T00:03:00Z","windows":[{"kind":"session","used_percent":48,"resets_at":"2026-12-02T05:03:00Z"}]},
            {"id":"claude","label":"Claude","state":"OK","last_success_at":"2026-12-02T19:07:00Z","windows":[{"kind":"session","used_percent":21,"resets_at":"2026-12-02T22:23:00Z"}]}
        ]});
        let now = timestamp(&snapshot["generated_at"]).unwrap();
        let mut settings = Settings::default();
        let selected = |snapshot: &Value, settings: &Settings| {
            let options = providers(snapshot, settings);
            let provider = choice(&options, settings, snapshot, now).unwrap();
            let percent = usage(provider, primary(provider, settings), snapshot, now);
            (provider["id"].as_str().unwrap().to_owned(), percent)
        };
        assert_eq!(selected(&snapshot, &settings), ("claude".into(), Some(21.)));
        assert!(
            tooltip(&providers(&snapshot, &settings), &settings, &snapshot, now)
                .starts_with("Gemini ?\nClaude 21%")
        );
        settings.tray.provider = "gemini".into();
        assert_eq!(selected(&snapshot, &settings), ("gemini".into(), None));
        settings.tray.provider = "auto".into();

        snapshot["providers"][0]["windows"][0]["resets_at"] = json!("2026-12-02T22:23:00Z");
        assert_eq!(selected(&snapshot, &settings), ("claude".into(), Some(21.)));
        snapshot["providers"][1]["last_success_at"] = Value::Null;
        assert_eq!(selected(&snapshot, &settings), ("gemini".into(), None));
        snapshot["providers"][1]["last_success_at"] = snapshot["generated_at"].clone();
        snapshot["providers"][0]["captured_at"] = snapshot["generated_at"].clone();
        snapshot["providers"][0]["windows"][0]["resets_at"] = snapshot["generated_at"].clone();
        assert_eq!(selected(&snapshot, &settings), ("claude".into(), Some(21.)));
        snapshot["providers"][1]["windows"][0]["used_percent"] = Value::Null;
        assert_eq!(selected(&snapshot, &settings), ("claude".into(), None));
    }
}

#[cfg(test)]
#[test]
fn tray_usage_checks_stale_flags_and_future_row_and_snapshot_times() {
    let now = timestamp(&serde_json::json!("2026-12-02T18:35:00Z")).unwrap();
    let mut snapshot = serde_json::json!({"generated_at": now.to_rfc3339()});
    let mut provider = serde_json::json!({"state": "OK", "captured_at": now.to_rfc3339()});
    let mut window = serde_json::json!({"used_percent": 94, "stale": true});
    assert_eq!(usage(&provider, &window, &snapshot, now), None);
    window["stale"] = false.into();
    let future = (now + Duration::minutes(1)).to_rfc3339();
    window["captured_at"] = future.clone().into();
    assert_eq!(usage(&provider, &window, &snapshot, now), None);
    window.as_object_mut().unwrap().remove("captured_at");
    provider["captured_at"] = future.clone().into();
    assert_eq!(usage(&provider, &window, &snapshot, now), None);
    provider["captured_at"] = now.to_rfc3339().into();
    snapshot["generated_at"] = future.into();
    assert_eq!(usage(&provider, &window, &snapshot, now), None);
}

#[cfg(test)]
#[test]
fn tooltip_counts_down_and_respects_the_forecast_setting() {
    let now = timestamp(&serde_json::json!("2026-12-02T18:35:00Z")).unwrap();
    let snapshot = serde_json::json!({"generated_at": now.to_rfc3339(), "providers": [{
        "id": "claude", "state": "OK", "captured_at": now.to_rfc3339(), "windows": [{
            "used_percent": 50, "resets_at": (now + Duration::hours(1)).to_rfc3339(),
            "forecast": {"will_last": false, "minutes_to_limit": 6,
                         "exhausts_at": (now + Duration::minutes(6)).to_rfc3339()}
        }]
    }]});
    let mut settings = Settings::default();
    let options = providers(&snapshot, &settings);
    assert!(tooltip(&options, &settings, &snapshot, now).contains("limit ~6m"));
    assert!(tooltip(&options, &settings, &snapshot, now + Duration::minutes(5)).contains("limit ~1m"));
    settings.show_forecast = false;
    assert!(!tooltip(&options, &settings, &snapshot, now).contains("limit ~"));
}

#[cfg(test)]
#[test]
fn configured_provider_that_needs_sign_in_falls_back_to_auto() {
    let now = timestamp(&serde_json::json!("2026-12-02T18:35:00Z")).unwrap();
    let snapshot = serde_json::json!({"generated_at": now.to_rfc3339(), "providers": [
        {"id":"claude", "state":"AUTH_REQUIRED"},
        {"id":"codex", "state":"OK", "captured_at":now.to_rfc3339(),
         "windows":[{"kind":"session","used_percent":80}]}
    ]});
    let mut settings = Settings::default();
    settings.tray.provider = "claude".into();
    let options = providers(&snapshot, &settings);
    assert_eq!(choice(&options, &settings, &snapshot, now).unwrap()["id"], "codex");
}

#[cfg(test)]
#[test]
fn tooltip_hides_dynamic_provider_label_without_account_metadata() {
    let now = timestamp(&serde_json::json!("2026-12-02T18:35:00Z")).unwrap();
    let snapshot = serde_json::json!({"providers":[{"id":"claude","state":"OK","label":"FictionalTeam"}]});
    let options = [&snapshot["providers"][0]];
    let mut settings = Settings::default();
    settings.privacy.hide_account = true;
    assert!(!tooltip(&options, &settings, &snapshot, now).contains("FictionalTeam"));
}
