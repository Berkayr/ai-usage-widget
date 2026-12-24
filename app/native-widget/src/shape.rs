//! The shapes besides the portrait one: which providers they show, their size and the dial of the circle.
//! Follows `sizing.js`, `shapes.css` and `round.js`.

use quotacore::json::Object;
use quotacore::value::truthy;
use slint::{Model, ModelRc, SharedString, VecModel};

use crate::providers::{base_id, featured};
use crate::{Card, Dial, DialRing, Widget, WidgetShape};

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
pub fn show(widget: &Widget, providers: &[Object], mut cards: Vec<Card>, settings: &Object) -> Vec<Card> {
    let shape = of(settings);
    widget.set_shape(shape);
    let is_round = matches!(shape, WidgetShape::Circle | WidgetShape::Pill);
    if is_round {
        // Too small for the button and its list.
        widget.set_limits_label(SharedString::new());
    }
    if shape == WidgetShape::Landscape && cards.len() > 1 {
        // These cards are too narrow for both.
        cards.iter_mut().filter(|card| !card.badge.is_empty()).for_each(|card| card.plan = SharedString::new());
    }
    let (shaped, portrait) = match shape {
        WidgetShape::Portrait => (Vec::new(), cards),
        _ if is_round => (chosen(providers, cards, settings), Vec::new()),
        _ => (cards, Vec::new()),
    };
    widget.set_shaped_height(size(shape, shaped.len()).map_or(0.0, |(_, height)| height));
    if shape == WidgetShape::Circle {
        widget.set_dial(dial(providers, &shaped, settings));
    }
    widget.set_shaped_cards(ModelRc::new(VecModel::from(shaped)));
    portrait
}

/// Round shapes show up to three providers, which the settings can name.
fn chosen(providers: &[Object], cards: Vec<Card>, settings: &Object) -> Vec<Card> {
    let Some(names) = settings.field("widgetProviders").as_array() else {
        return cards.into_iter().take(3).collect();
    };
    let names: Vec<&str> = names.iter().filter_map(|name| name.as_str()).collect();
    let has_pool = names.iter().any(|name| name.contains('~'));
    let is_chosen = |provider: &Object| {
        provider.text("id").is_some_and(|id| names.contains(&id)) || (!has_pool && names.contains(&base_id(provider)))
    };
    cards.into_iter().zip(providers).filter(|(_, provider)| is_chosen(provider)).map(|(card, _)| card).take(3).collect()
}

fn dial(providers: &[Object], cards: &[Card], settings: &Object) -> Dial {
    let shown: Vec<Object> =
        providers.iter().filter(|provider| cards.iter().any(|card| provider.text("id") == Some(&card.id))).cloned().collect();
    let ring = |card: &Card, index: usize| {
        let quota = card.rings.row_data(index).unwrap_or_else(|| crate::Row { used: -1.0, pace: -1.0, ..Default::default() });
        DialRing { used: quota.used, pace: quota.pace, level: quota.level, tone: card.edge }
    };
    let rings: Vec<DialRing> = match cards {
        [card] => (0..card.rings.row_count()).map(|index| ring(card, index)).collect(),
        _ => cards.iter().map(|card| ring(card, 0)).collect(),
    };
    let rings = ModelRc::new(VecModel::from(rings));
    let words = |name: &str, other: &str| Dial {
        rings: rings.clone(),
        value: "—".into(),
        name: name.into(),
        other: other.into(),
        ..Dial::default()
    };
    if cards.is_empty() {
        return words("NO ACTIVE PROVIDERS", "Choose providers in Settings");
    }
    let Some(card) = featured(&shown, settings).and_then(|index| cards.get(index)) else {
        return words("ALL PROVIDERS", "Select a featured provider");
    };
    let quota = card.rings.row_data(0);
    let quota = quota.or_else(|| card.rows.row_data(0));
    let Some(quota) = quota else { return words(&card.name, &card.empty_title) };
    let other = match card.rings.row_data(1) {
        Some(other) => format!("{} {}", other.label, other.value).into(),
        None if quota.is_balance => quota.label.clone(),
        None => SharedString::new(),
    };
    let reset = if quota.limit.is_empty() { quota.reset } else { quota.limit };
    Dial { rings, value: quota.value, name: card.name.clone(), other, reset, is_limit_soon: quota.limit_soon }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::Desktop;
    use crate::look::Look;
    use crate::{model, providers};
    use quotacore::json::parse;
    use quotacore::time::Stamp;

    fn object(text: &str) -> Object {
        parse(text).unwrap().as_object().unwrap().clone()
    }

    fn dial_of(settings: &str) -> (Dial, usize) {
        let settings = object(settings);
        let snapshot = object(include_str!("../../src/sample-snapshot.json"));
        let now = Stamp::parse("2026-10-31T18:42:00+00:00").unwrap();
        let providers = providers::shown(&snapshot, &settings, now);
        let cards = model::cards(&providers, &settings, &Look::of(&settings, &Desktop::default()), now);
        let cards = chosen(&providers, cards, &settings);
        (dial(&providers, &cards, &settings), cards.len())
    }

    #[test]
    fn the_old_strip_theme_is_a_strip_until_it_is_saved_again() {
        assert_eq!(of(&object(r#"{"theme":"compact-strip"}"#)), WidgetShape::Strip);
        assert_eq!(of(&object(r#"{"theme":"compact-strip","shape":"portrait","stripLayoutVersion":1}"#)), WidgetShape::Portrait);
        assert_eq!(of(&object(r#"{"shape":"heart"}"#)), WidgetShape::Portrait);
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
