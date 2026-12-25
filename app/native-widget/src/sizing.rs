//! The size of the widget, as `sizing.js` works it out.

use quotacore::json::Object;
use quotacore::value::plain_number;

use crate::{WidgetShape, quote, shape};

pub const WIDTH: f32 = 340.0;
pub const PRESETS: [(&str, f64); 5] =
    [("Small", 85.0), ("Medium", 100.0), ("Large", 120.0), ("X-Large", 150.0), ("2X-Large", 200.0)];

/// Design pixels for this many cards: header, footer and borders, then 200 and a gap for each card,
/// and what is `open` besides them.
pub fn height(settings: &Object, cards: usize, open: f32) -> f32 {
    let quote = if quote::is_shown(settings) { 320.0 } else { 0.0 };
    quote + open + 116.0 + cards.max(1) as f32 * 210.0
}

/// The chosen size with its percentage, and the fine-tuning. A file without them has a scale.
pub fn preset(settings: &Object) -> ((&'static str, f64), f64) {
    let name = match settings.text("sizePreset") {
        Some("Normal") => Some("Medium"),
        Some("Huge") => Some("X-Large"),
        name => name,
    };
    let number = |key: &str| plain_number(settings.field(key)).unwrap_or(100.0);
    let scale = number("scale").clamp(10.0, 300.0);
    let (preset, tune) = match PRESETS.into_iter().find(|(known, _)| Some(*known) == name) {
        Some(preset) => (preset, number("fineTune")),
        None => {
            let distance = |preset: &(&str, f64)| (preset.1 - scale).abs();
            let nearest = PRESETS.into_iter().min_by(|a, b| distance(a).total_cmp(&distance(b)));
            let nearest = nearest.unwrap_or(PRESETS[1]);
            (nearest, scale / nearest.1 * 100.0)
        }
    };
    (preset, tune.clamp(50.0, 150.0))
}

/// Many cards on a low screen scroll below this scale instead of shrinking further.
const LEGIBLE: f32 = 0.65;

/// The size of a design pixel on a screen with this free area, both in logical pixels.
pub fn scale(settings: &Object, cards: usize, open: f32, area: (f32, f32)) -> f32 {
    let shape = shape::of(settings);
    let is_portrait = shape == WidgetShape::Portrait;
    let (width, height) = shape::size(shape, cards)
        .map(|(width, height)| (width, height + open))
        .unwrap_or_else(|| (WIDTH, height(settings, cards, open)));
    let (across, down) = ((area.0 / width).max(0.1), (area.1 / height).max(0.1));
    // Never more than half of the screen.
    let half = (across * down / 2.0).sqrt();
    let most = across.min(down).min(half);
    let most = if is_portrait { most.max(LEGIBLE.min(across)) } else { most };
    let number = |key: &str, or: f64| plain_number(settings.field(key)).unwrap_or(or);
    if settings.text("sizeMode") == Some("screen") && (is_portrait || shape == WidgetShape::Strip) {
        let fraction = number("fitFraction", 1.0);
        let fraction = if [1.0, 0.75, 0.5].contains(&fraction) || (fraction - 1.0 / 3.0).abs() < 1e-6 { fraction } else { 1.0 };
        let whole = if is_portrait { down } else { across };
        let wanted = f64::from(whole) * fraction * (number("fitFineTune", 100.0) / 100.0).clamp(0.5, 1.5);
        return (wanted as f32).min(if is_portrait { across * 0.3 } else { most }).min(most);
    }
    let ((_, percent), tune) = preset(settings);
    let wanted = percent * tune / 100.0;
    ((wanted / 100.0) as f32).min(most)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values come from fittedGeometry in sizing.js.
    #[test]
    fn follows_the_size_settings() {
        let area = (1904.0, 1064.0);
        let fixed = |preset: &str| scale(&Object::new().with("sizePreset", preset), 3, 0.0, area);
        assert_eq!((fixed("Medium"), fixed("Small"), fixed("Unknown")), (1.0, 0.85, 1.0));
        assert!((fixed("2X-Large") - 1064.0 / 746.0).abs() < 1e-5);
        assert_eq!(scale(&Object::new().with("scale", 120), 3, 0.0, area), 1.2);
        assert!((scale(&Object::new().with("quoteEnabled", true), 3, 0.0, area) - 1064.0 / 1066.0).abs() < 1e-5);
        let screen = Object::new().with("sizeMode", "screen").with("fitFraction", 0.5);
        assert!((scale(&screen, 3, 0.0, area) - 532.0 / 746.0).abs() < 1e-5);
        let pill = |settings: Object| scale(&settings.with("shape", "pill"), 3, 0.0, area);
        assert_eq!((pill(Object::new()), pill(screen)), (1.0, 1.0));
        let strip = Object::new().with("shape", "strip").with("sizeMode", "screen").with("fitFraction", 0.5);
        assert!((scale(&strip, 3, 0.0, area) - 952.0 / 960.0).abs() < 1e-5);
        // Ten cards would need a third of the size.
        assert_eq!(scale(&Object::new(), 10, 0.0, (640.0, 450.0)), 0.65);
    }
}
