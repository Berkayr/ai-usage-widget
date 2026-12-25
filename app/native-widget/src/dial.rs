//! The rings of the circle shape, as `round.js` draws them: their lines, their labels and the text inside.

use std::f32::consts::TAU;
use std::fmt::Write;

use quotacore::json::Object;
use slint::{Model, ModelRc, SharedString, VecModel};

use crate::model::place;
use crate::providers::featured;
use crate::{Card, Dial, DialCap, DialRing, DialService, Row};

const CENTER: f32 = 170.0;

/// How a theme draws its rings. Dashes are pairs of a line and a gap, in percent of the circle.
struct Style {
    width: f32,
    cap: DialCap,
    dashes: &'static [[f32; 2]],
}

fn style(settings: &Object) -> Style {
    let (width, cap, dashes): (_, _, &[[f32; 2]]) = match settings.text("theme").unwrap_or_default() {
        "brutalist" => (12.0, DialCap::Butt, &[]),
        "circular-rings" => (13.0, DialCap::Round, &[]),
        "dot-matrix" => (7.0, DialCap::Round, &[[0.1, 3.0]]),
        "retro-lcd" => (9.0, DialCap::Butt, &[[1.3, 0.7]]),
        "terminal" => (4.0, DialCap::Butt, &[[1.0, 1.0]]),
        "frosted-glass" => (8.0, DialCap::Round, &[]),
        "minimal-pace" => (2.0, DialCap::Butt, &[]),
        "compact-strip" => (5.0, DialCap::Square, &[]),
        "reactor" => (9.0, DialCap::Butt, &[[9.0, 1.0]]),
        _ => (6.0, DialCap::Round, &[]),
    };
    let zoom = if settings.text("colorMode") == Some("vivid") { 1.12 } else { 1.0 };
    Style { width: width * zoom, cap, dashes }
}

/// Without colors, the dashes tell the providers apart.
const IDENTITIES: [&[[f32; 2]]; 12] = [
    &[],
    &[[6.0, 2.0]],
    &[[1.0, 2.0]],
    &[[8.0, 2.0], [1.0, 2.0]],
    &[[3.0, 3.0]],
    &[[1.0, 1.0], [4.0, 1.0]],
    &[[8.0, 4.0]],
    // An odd number of parts repeats with lines and gaps swapped.
    &[[1.0, 4.0], [1.0, 1.0], [4.0, 1.0]],
    &[[2.0, 3.0], [2.0, 2.0], [3.0, 2.0]],
    &[[3.0, 1.0], [3.0, 3.0], [1.0, 3.0]],
    &[[4.0, 2.0]],
    &[[5.0, 2.0]],
];

fn point(radius: f32, percent: f32) -> (f32, f32) {
    let (sin, cos) = (percent / 100.0 * TAU).sin_cos();
    (CENTER + radius * sin, CENTER - radius * cos)
}

/// A ring from the top to this percentage as path commands.
fn arcs(radius: f32, until: f32, dashes: &[[f32; 2]]) -> SharedString {
    let mut path = String::new();
    let mut arc = |from: f32, to: f32| {
        // Half a circle at most, as a whole one would end where it starts.
        let middle = (from + to) / 2.0;
        let [start, middle, end] = [from, middle, to].map(|percent| point(radius, percent));
        let _ = write!(
            path,
            "M {:.2} {:.2} A {radius} {radius} 0 0 1 {:.2} {:.2} A {radius} {radius} 0 0 1 {:.2} {:.2} ",
            start.0, start.1, middle.0, middle.1, end.0, end.1
        );
    };
    if until <= 0.0 {
        return SharedString::new();
    }
    if dashes.is_empty() {
        arc(0.0, until);
        return path.into();
    }
    let mut from = 0.0;
    for pair in dashes.iter().cycle() {
        if from >= until {
            break;
        }
        arc(from, (from + pair[0]).min(until));
        from += pair[0] + pair[1];
    }
    path.into()
}

/// Where the percentage of a ring stands, from the center: near the end of its line, moved along the ring
/// until it is clear of the text inside, the buttons above and the other labels.
fn label_place(used: f32, index: usize, placed: &[(f32, f32)]) -> Option<(f32, f32)> {
    let radius = 133.0 - index as f32 * 17.0;
    let angle = used / 100.0 * TAU;
    let is_clear = |&(x, y): &(f32, f32)| {
        let (across, down) = (x.abs(), y.abs());
        (across + 22.0).hypot(down + 10.0) <= 160.0
            && !(across < 40.0 && y < -105.0)
            && !(across < 96.0 && down < 65.0)
            && !placed.iter().any(|other| (other.0 - x).abs() < 46.0 && (other.1 - y).abs() < 22.0)
    };
    let steps = (0..70).map(|step: i32| ((step + 1) / 2) as f32 * 0.12 * if step % 2 == 1 { 1.0 } else { -1.0 });
    steps.map(|step| angle + step).map(|angle| (radius * angle.sin(), -radius * angle.cos())).find(is_clear)
}

fn rings(providers: &[Object], cards: &[Card], settings: &Object) -> Vec<DialRing> {
    let style = style(settings);
    let is_mono = settings.text("colorMode") == Some("mono") && cards.len() > 1;
    let quotas: Vec<(usize, Option<Row>)> = match cards {
        [card] => card.rings.iter().map(|row| (0, Some(row))).collect(),
        _ => cards.iter().enumerate().map(|(index, card)| (index, card.rings.row_data(0))).collect(),
    };
    let mut placed = Vec::new();
    let ring = |(index, (card, quota)): (usize, (usize, Option<Row>))| {
        let quota = quota.unwrap_or_else(|| Row { value: "—".into(), used: -1.0, pace: -1.0, ..Row::default() });
        let radius = 151.0 - index as f32 * 17.0;
        let used = quota.used.clamp(0.0, 100.0);
        let dashes = if is_mono { IDENTITIES[place(&providers[card]).unwrap_or(card) % IDENTITIES.len()] } else { style.dashes };
        let label = label_place(used, index, &placed);
        placed.extend(label);
        let end = point(radius, used);
        let (from, to) =
            (point(radius - style.width / 2.0 - 2.0, quota.pace), point(radius + style.width / 2.0 + 2.0, quota.pace));
        let middle = point(radius, quota.pace);
        let mark = format!("M {:.2} {:.2} L {:.2} {:.2}", from.0, from.1, to.0, to.1);
        DialRing {
            track: arcs(radius, 100.0, dashes),
            fill: arcs(radius, used, dashes),
            mark: if quota.pace >= 0.0 { mark.into() } else { SharedString::new() },
            mark_x: middle.0,
            mark_y: middle.1,
            level: quota.level,
            end_x: end.0,
            end_y: end.1,
            tone: cards[card].edge,
            label: if label.is_some() { quota.value } else { SharedString::new() },
            label_x: CENTER + label.unwrap_or_default().0,
            label_y: CENTER + label.unwrap_or_default().1,
        }
    };
    quotas.into_iter().enumerate().map(ring).collect()
}

/// The providers are those of the cards, in the same order.
pub fn dial(providers: &[Object], cards: &[Card], settings: &Object) -> Dial {
    let Style { width, cap, .. } = style(settings);
    let core: SharedString = match settings.text("theme") {
        Some("reactor") => arcs(80.0, 100.0, &[[1.2, 0.8]]),
        _ => SharedString::new(),
    };
    let rings = ModelRc::new(VecModel::from(rings(providers, cards, settings)));
    let degraded = cards.iter().filter(|card| !card.service.is_empty());
    let services: Vec<_> =
        degraded.map(|card| DialService { id: card.service.clone(), name: card.name.clone(), logo: card.logo.clone() }).collect();
    let service_names = services.iter().map(|service| service.name.as_str()).collect::<Vec<_>>().join(" ").into();
    let services = ModelRc::new(VecModel::from(services));
    let base = Dial { rings, services, service_names, line_width: width, cap, core, ..Dial::default() };
    let words = |name: &str, other: &str| Dial { value: "—".into(), name: name.into(), other: other.into(), ..base.clone() };
    if cards.is_empty() {
        return words("NO ACTIVE PROVIDERS", "Choose providers in Settings");
    }
    let Some(card) = featured(providers, settings).and_then(|index| cards.get(index)) else {
        return words("ALL PROVIDERS", "Select a featured provider");
    };
    let quota = card.rings.row_data(0).or_else(|| card.rows.row_data(0));
    let Some(quota) = quota else { return words(&card.name, &card.empty_title) };
    let other = match card.rings.row_data(1) {
        Some(other) => format!("{} {}", other.label, other.value).into(),
        None if quota.is_balance => quota.label.clone(),
        None => SharedString::new(),
    };
    Dial {
        value: quota.value,
        name: card.name.clone(),
        other,
        reset: quota.reset,
        limit: quota.limit,
        is_limit_soon: quota.limit_soon,
        ..base
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rings_are_drawn_in_dashes_up_to_the_usage() {
        assert_eq!(arcs(100.0, 0.0, &[]), "");
        assert_eq!(arcs(100.0, 50.0, &[]), "M 170.00 70.00 A 100 100 0 0 1 270.00 170.00 A 100 100 0 0 1 170.00 270.00 ");
        let count = |until: f32, dashes: &[[f32; 2]]| arcs(100.0, until, dashes).matches('M').count();
        assert_eq!(
            (count(100.0, &[[1.0, 1.0]]), count(5.0, &[[1.0, 1.0]]), count(100.0, &[[8.0, 2.0], [1.0, 2.0]])),
            (50, 3, 15)
        );
    }

    // Expected places come from labelPosition in round.js.
    #[test]
    fn labels_stay_clear_of_the_text_and_of_each_other() {
        let mut placed = Vec::new();
        for (index, used) in [34.0, 8.0, 12.0].into_iter().enumerate() {
            placed.extend(label_place(used, index, &placed));
        }
        let rounded: Vec<_> = placed.iter().map(|(x, y)| (x.round() as i32, y.round() as i32)).collect();
        assert_eq!(rounded, [(112, 71), (56, -102), (68, -72)]);
        assert_eq!(label_place(0.0, 0, &[]).map(|(x, _)| x.abs() >= 40.0), Some(true));
    }
}
