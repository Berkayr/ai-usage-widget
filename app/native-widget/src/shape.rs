//! The shapes besides the portrait one: which providers they show, and their size.
//! Follows `sizing.js`, `shapes.css` and `round.js`.

use quotacore::json::Object;
use quotacore::value::truthy;
use slint::{ModelRc, SharedString, VecModel};

use crate::dial::dial;
use crate::paint::Part;
use crate::providers::base_id;
use crate::{Card, Widget, WidgetShape};

/// The square shows its providers in pages of this many.
pub const PAGE: usize = 4;

/// Between a round shape and the panel beside it, in design pixels.
pub const GAP: f32 = 8.0;

pub fn of(settings: &Object) -> WidgetShape {
    match settings.text("shape") {
        Some("landscape") => WidgetShape::Landscape,
        Some("square") => WidgetShape::Square,
        Some("circle") => WidgetShape::Circle,
        Some("pill") => WidgetShape::Pill,
        Some("strip") => WidgetShape::Strip,
        // This theme was a strip before there were shapes.
        None | Some("portrait")
            if settings.text("theme") == Some("compact-strip") && !truthy(settings.field("stripLayoutVersion")) =>
        {
            WidgetShape::Strip
        }
        _ => WidgetShape::Portrait,
    }
}

/// Width and height in design pixels; the portrait shape has the height of its contents.
pub fn size(shape: WidgetShape, cards: usize) -> Option<(f32, f32)> {
    match shape {
        WidgetShape::Landscape => Some((680.0, 340.0)),
        WidgetShape::Square | WidgetShape::Circle => Some((340.0, 340.0)),
        WidgetShape::Pill => Some((480.0, 120.0)),
        WidgetShape::Strip => Some((30.0 + cards.max(1) as f32 * 310.0, 326.0)),
        _ => None,
    }
}

/// The corner of the surface, where the shape decides it instead of the theme.
pub fn radius(shape: WidgetShape) -> Option<f32> {
    match shape {
        WidgetShape::Circle => Some(170.0),
        WidgetShape::Pill => Some(60.0),
        _ => None,
    }
}

/// Fills the widget for its shape. The portrait shape gets its cards back.
pub fn show(widget: &Widget, providers: &[Object], mut cards: Vec<Card>, settings: &Object, history: f32) -> Vec<Card> {
    let shape = of(settings);
    widget.set_shape(shape);
    if shape == WidgetShape::Portrait {
        widget.set_shaped_height(0.0);
        widget.set_shaped_cards(ModelRc::default());
        return cards;
    }
    if shape == WidgetShape::Landscape && cards.len() > 1 {
        // These cards are too narrow for both.
        cards.iter_mut().filter(|card| !card.badge.is_empty()).for_each(|card| card.plan = SharedString::new());
    }
    widget.set_shaped_height(size(shape, cards.len()).map_or(0.0, |(_, height)| height + history));
    if shape == WidgetShape::Circle {
        widget.set_dial(dial(providers, &cards, settings));
    }
    widget.set_shaped_cards(ModelRc::new(VecModel::from(cards)));
    Vec::new()
}

/// Without cards of their own, for a few providers.
pub fn is_round(shape: WidgetShape) -> bool {
    matches!(shape, WidgetShape::Circle | WidgetShape::Pill)
}

/// The panel, whose width includes the gap, and the shape beside it. `sides` tells whether the panel is on the
/// left, and whether the shape is at the bottom. Nothing without a gap: they are one surface then.
pub fn beside_panel(own: (u32, u32), panel: (u32, u32, u32), radius: (f32, f32), sides: [bool; 2]) -> Vec<Part> {
    let (width, gap, height) = panel;
    if gap == 0 {
        return Vec::new();
    }
    let left = if sides[0] { (0, width) } else { (own.0 + gap, 0) };
    let top = if sides[1] { height.saturating_sub(own.1) } else { 0 };
    vec![
        Part { left: left.0, top: 0, width: width.saturating_sub(gap), height, radius: radius.0 },
        Part { left: left.1, top, width: own.0, height: own.1.min(height), radius: radius.1 },
    ]
}

/// Round shapes show up to three providers, which the settings can name.
pub fn chosen(providers: Vec<Object>, settings: &Object) -> Vec<Object> {
    if !is_round(of(settings)) {
        return providers;
    }
    let Some(names) = settings.field("widgetProviders").as_array() else {
        return providers.into_iter().take(3).collect();
    };
    let names: Vec<&str> = names.iter().filter_map(|name| name.as_str()).collect();
    let has_pool = names.iter().any(|name| name.contains('~'));
    let is_chosen = |provider: &Object| {
        provider.text("id").is_some_and(|id| names.contains(&id)) || (!has_pool && names.contains(&base_id(provider)))
    };
    providers.into_iter().filter(is_chosen).take(3).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Dial;
    use crate::desktop::Desktop;
    use crate::look::Look;
    use crate::{model, providers};
    use quotacore::json::parse;
    use quotacore::time::Stamp;
    use slint::Model;

    fn object(text: &str) -> Object {
        parse(text).unwrap().as_object().unwrap().clone()
    }

    fn dial_of(settings: &str) -> (Dial, usize) {
        let settings = object(settings);
        let snapshot = object(include_str!("../../src/sample-snapshot.json"));
        let now = Stamp::parse("2026-10-31T18:42:00+00:00").unwrap();
        let providers = providers::shown(&snapshot, &settings, now);
        let providers = chosen(providers, &settings);
        let cards = model::cards(&providers, &settings, &Look::of(&settings, &Desktop::default()), now);
        (dial(&providers, &cards, &settings), cards.len())
    }

    #[test]
    fn the_old_strip_theme_is_a_strip_until_it_is_saved_again() {
        assert_eq!(of(&object(r#"{"theme":"compact-strip"}"#)), WidgetShape::Strip);
        assert_eq!(of(&object(r#"{"theme":"compact-strip","shape":"portrait","stripLayoutVersion":1}"#)), WidgetShape::Portrait);
        assert_eq!(of(&object(r#"{"shape":"heart"}"#)), WidgetShape::Portrait);
    }

    #[test]
    fn a_panel_stands_beside_a_round_shape() {
        let at = |sides| beside_panel((480, 120), (368, 8, 560), (8.0, 60.0), sides);
        let place = |part: &Part| (part.left, part.top, part.width, part.height);
        assert_eq!(at([true, true]).iter().map(place).collect::<Vec<_>>(), [(0, 0, 360, 560), (368, 440, 480, 120)]);
        assert_eq!(at([false, false]).iter().map(place).collect::<Vec<_>>(), [(488, 0, 360, 560), (0, 0, 480, 120)]);
    }

    #[test]
    fn the_dial_shows_the_featured_provider() {
        let (dial, count) = dial_of(r#"{"shape":"circle"}"#);
        assert_eq!((count, dial.rings.row_count()), (3, 3));
        // The highest usage of the three.
        assert_eq!((dial.name.as_str(), dial.other.as_str()), ("Codex", "Weekly 77%"));
        let (dial, count) = dial_of(r#"{"shape":"circle","widgetProviders":["claude"]}"#);
        assert_eq!((count, dial.rings.row_count(), dial.value.as_str()), (1, 2, "34%"));
        let (dial, _) = dial_of(r#"{"shape":"circle","widgetProviders":[]}"#);
        assert_eq!(dial.name, "NO ACTIVE PROVIDERS");
        assert_eq!(dial_of(r#"{"shape":"circle","featuredProvider":"none"}"#).0.name, "ALL PROVIDERS");
    }
}
