//! Where the widget goes, as `placement.rs` of the desktop app decides.

use quotacore::json::Object;
use quotacore::value::plain_number;

/// The least distance from the edges of the screen.
const INSET: i32 = 8;

pub struct Monitor {
    pub name: String,
    pub size: (i32, i32),
}

/// The monitor to use, or None to hide until the chosen one returns.
pub fn monitor<'a>(settings: &Object, monitors: &'a [Monitor]) -> Option<&'a Monitor> {
    let named = |name: Option<&str>| monitors.iter().find(|monitor| Some(monitor.name.as_str()) == name);
    let placement = settings.field("placement");
    let older = settings.field("linux").field("monitor");
    let by_index = || monitors.get(plain_number(older)? as usize);
    let wanted = placement.text("monitor").or(older.as_str());
    let chosen = if wanted.is_some() { named(wanted) } else { by_index() };
    if chosen.is_some() {
        return chosen;
    }
    match placement.text("disconnected") {
        Some("hide") if wanted.is_some() => None,
        Some("monitor") => named(placement.text("fallbackMonitor")).or(monitors.first()),
        // Wayland does not tell which monitor is the primary one.
        _ => monitors.first(),
    }
}

/// Parts of the free room to the left of the widget and above it.
pub fn ratios(settings: &Object) -> (f64, f64) {
    let placement = settings.field("placement");
    let ratio = |[key, other]: [&str; 2], default: f64| {
        plain_number(placement.field(key)).or(plain_number(placement.field(other))).unwrap_or(default).clamp(0.0, 1.0)
    };
    match settings.text("position") {
        Some("Free") => (ratio(["x_ratio", "xRatio"], 1.0), ratio(["y_ratio", "yRatio"], 0.0)),
        position => {
            let position = position.unwrap_or("Top right");
            let is_left = position.ends_with("left");
            (if is_left { 0.0 } else { 1.0 }, if position.starts_with("Top") { 0.0 } else { 1.0 })
        }
    }
}

/// A distance from the left or the top as a part of the free room.
pub fn part(offset: f64, room: i32) -> f64 {
    if room <= 0 { 0.0 } else { (offset / f64::from(room)).clamp(0.0, 1.0) }
}

pub fn margin(settings: &Object) -> i32 {
    if settings.text("position") == Some("Free") {
        return INSET;
    }
    plain_number(settings.field("linux").field("margin")).unwrap_or(12.0).clamp(INSET.into(), 64.0) as i32
}

/// A distance from the nearer edge, which stays right when a panel appears on the other side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub is_far: bool,
    pub distance: i32,
}

/// Where to put the widget along one side of the screen with this much free room.
pub fn edge(ratio: f64, room: i32, margin: i32, snap: Option<&str>) -> Edge {
    let room = room.max(0);
    let mut at = (ratio * f64::from(room)).round() as i32;
    match snap {
        Some("grid") => at = (f64::from(at) / 8.0).round() as i32 * 8,
        Some("edges") => at = [0, room / 2, room].into_iter().find(|line| (at - line).abs() <= 12).unwrap_or(at),
        _ => {}
    }
    let inset = margin.min(room / 2);
    let at = at.clamp(inset, room - inset);
    let is_far = at > room / 2;
    Edge { is_far, distance: if is_far { room - at } else { at } }
}

/// Makes room for a panel, so that the cards stay where they are.
pub fn beside([mut across, down]: [Edge; 2], (panel, is_left): (i32, bool)) -> [Edge; 2] {
    if across.is_far != is_left {
        across.distance = (across.distance - panel).max(0);
    }
    [across, down]
}

/// How far the widget is from the edges of the screen, across and down.
pub fn edges(settings: &Object, (x, y): (f64, f64), room: [i32; 2]) -> [Edge; 2] {
    let snap = settings.field("placement").text("snap");
    let margin = margin(settings);
    [edge(x, room[0], margin, snap), edge(y, room[1], margin, snap)]
}

impl Edge {
    /// The distance from the left or the top.
    pub fn offset(self, room: i32) -> i32 {
        if self.is_far { room - self.distance } else { self.distance }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quotacore::json::parse;

    fn object(text: &str) -> Object {
        parse(text).unwrap().as_object().unwrap().clone()
    }

    #[test]
    fn a_missing_monitor_is_replaced_or_awaited() {
        let monitors = ["eDP-1", "DP-1", "DP-2"].map(|name| Monitor { name: name.into(), size: (1920, 1080) });
        let name = |settings: &str| monitor(&object(settings), &monitors).map(|monitor| monitor.name.as_str());
        assert_eq!(name("{}"), Some("eDP-1"));
        assert_eq!(name(r#"{"linux":{"monitor":2}}"#), Some("DP-2"));
        assert_eq!(name(r#"{"linux":{"monitor":"DP-1"},"placement":{"monitor":"DP-2"}}"#), Some("DP-2"));
        assert_eq!(name(r#"{"placement":{"monitor":"HDMI-A-1"}}"#), Some("eDP-1"));
        assert_eq!(name(r#"{"placement":{"monitor":"HDMI-A-1","disconnected":"hide"}}"#), None);
        let other = r#"{"placement":{"monitor":"HDMI-A-1","disconnected":"monitor","fallbackMonitor":"DP-1"}}"#;
        assert_eq!(name(other), Some("DP-1"));
    }

    #[test]
    fn the_widget_stays_inside_the_screen_and_snaps() {
        let at = |ratio, snap| edge(ratio, 1000, 8, snap).offset(1000);
        assert_eq!([0.0, 0.3, 1.0].map(|ratio| at(ratio, None)), [8, 300, 992]);
        assert_eq!([0.303, 0.49, 0.995].map(|ratio| at(ratio, Some("grid"))), [304, 488, 992]);
        assert_eq!([0.303, 0.49, 0.995].map(|ratio| at(ratio, Some("edges"))), [303, 500, 992]);
        assert_eq!(edge(1.0, 1000, 12, None), Edge { is_far: true, distance: 12 });
        assert_eq!(edge(1.0, -5, 12, None), Edge { is_far: false, distance: 0 });
    }

    #[test]
    fn corners_ignore_the_free_position() {
        assert_eq!(ratios(&object(r#"{"position":"Bottom left","placement":{"x_ratio":0.4}}"#)), (0.0, 1.0));
        assert_eq!(ratios(&object(r#"{"position":"Free","placement":{"xRatio":0.4,"y_ratio":2}}"#)), (0.4, 1.0));
    }
}
