//! What each theme draws besides its colors: the measures and shapes of its CSS.

use quotacore::json::Object;
use quotacore::value::plain_number;

pub enum Meter {
    Bar,
    /// Narrow blocks in the middle of the row.
    Segments,
    /// Blocks that share the full width. Lengths are design pixels.
    Blocks {
        gap: f32,
        height: f32,
        radius: f32,
    },
    /// Dots over the full width.
    Dots,
    /// The same, but tiny and without a rail.
    Pearls,
}

pub struct Style {
    pub id: &'static str,
    pub name: &'static str,
    /// The palettes, shared with the desktop app.
    pub text: &'static str,
    pub radius: f32,
    pub card_radius: f32,
    /// An empty name is the font of the desktop.
    pub font: &'static str,
    pub meter: Meter,
    /// The accent draws every border, and prompts precede the headings.
    pub is_prompt: bool,
    /// Cards are open: a line below in place of a box.
    pub is_open: bool,
    /// A dashed line below the header.
    pub is_header_ruled: bool,
    /// Quotas stand side by side below large numbers.
    pub is_paired: bool,
    /// Side by side, each quota has a box of its own.
    pub is_boxed: bool,
    /// A thick frame inside the border, and headings in capitals.
    pub is_device: bool,
    /// Round meters, no borders around the widget and no footer.
    pub is_round: bool,
    /// Round, with glowing cards and headings on a chip.
    pub is_soft: bool,
    /// Each quota is one row of a table, with a thin bar.
    pub is_table: bool,
    /// Header and footer are bands over the full width, and cards have a colored top.
    pub is_banded: bool,
    /// Northern lights shine through the cards.
    pub is_aurora: bool,
    /// Borders are two pixels wide, headings black capitals.
    pub is_brutal: bool,
    /// Large dotted numbers in cards that are open except for a corner of lines.
    pub is_glyph: bool,
    /// Each quota is a strip of its own, and cards have no box.
    pub is_strip: bool,
    /// Rings around the main value stand beside the quotas.
    pub is_ringed: bool,
    /// A screen with scan lines, and brackets at the corners of the cards.
    pub is_hud: bool,
}

impl Style {
    /// Its meters stay opaque in calm colors, and mark the pace with a thin line.
    pub fn is_solid(&self) -> bool {
        self.is_round || self.is_table || self.is_banded || self.is_aurora
    }
}

const MONO: &str = "JetBrains Mono";
const SANS: &str = "Inter";

const SYSTEM: Style = Style {
    id: "system",
    name: "System",
    text: include_str!("../../src/themes/system/theme.json"),
    radius: 8.0,
    card_radius: 8.0,
    font: "",
    meter: Meter::Bar,
    is_prompt: false,
    is_open: false,
    is_header_ruled: false,
    is_paired: false,
    is_boxed: false,
    is_device: false,
    is_round: false,
    is_soft: false,
    is_table: false,
    is_banded: false,
    is_aurora: false,
    is_brutal: false,
    is_glyph: false,
    is_strip: false,
    is_ringed: false,
    is_hud: false,
};

pub const THEMES: [Style; 17] = [
    SYSTEM,
    Style {
        id: "liquid-glass",
        name: "Clear Glass",
        text: include_str!("../../src/themes/liquid-glass/theme.json"),
        radius: 22.0,
        card_radius: 0.0,
        ..SYSTEM
    },
    Style {
        id: "minimal-pace",
        name: "Minimal Pace",
        text: include_str!("../../src/themes/minimal-pace/theme.json"),
        radius: 16.0,
        card_radius: 0.0,
        font: MONO,
        meter: Meter::Segments,
        is_open: true,
        ..SYSTEM
    },
    Style {
        id: "terminal",
        name: "Terminal",
        text: include_str!("../../src/themes/terminal/theme.json"),
        radius: 0.0,
        card_radius: 0.0,
        font: MONO,
        meter: Meter::Segments,
        is_prompt: true,
        is_header_ruled: true,
        ..SYSTEM
    },
    Style {
        id: "dot-matrix",
        name: "Dot Matrix",
        text: include_str!("../../src/themes/dot-matrix/theme.json"),
        radius: 15.0,
        font: MONO,
        meter: Meter::Dots,
        is_header_ruled: true,
        ..SYSTEM
    },
    Style {
        id: "retro-lcd",
        name: "Retro LCD",
        text: include_str!("../../src/themes/retro-lcd/theme.json"),
        radius: 13.0,
        card_radius: 5.0,
        font: MONO,
        meter: Meter::Segments,
        is_paired: true,
        is_device: true,
        ..SYSTEM
    },
    Style {
        id: "frosted-glass",
        name: "Frosted Glass",
        text: include_str!("../../src/themes/frosted-glass/theme.json"),
        radius: 22.0,
        card_radius: 14.0,
        font: SANS,
        meter: Meter::Segments,
        is_paired: true,
        is_boxed: true,
        ..SYSTEM
    },
    Style {
        id: "pastel",
        name: "Pastel Pink",
        text: include_str!("../../src/themes/pastel/theme.json"),
        radius: 16.0,
        card_radius: 16.0,
        is_round: true,
        is_soft: true,
        ..SYSTEM
    },
    Style {
        id: "pebble",
        name: "Pebble",
        text: include_str!("../../src/themes/pebble/theme.json"),
        radius: 16.0,
        card_radius: 12.0,
        is_round: true,
        ..SYSTEM
    },
    Style {
        id: "crisp",
        name: "Crisp",
        text: include_str!("../../src/themes/crisp/theme.json"),
        radius: 3.0,
        card_radius: 3.0,
        is_table: true,
        ..SYSTEM
    },
    Style { id: "layer", name: "Layer", text: include_str!("../../src/themes/layer/theme.json"), is_banded: true, ..SYSTEM },
    Style {
        id: "aurora",
        name: "Aurora",
        text: include_str!("../../src/themes/aurora/theme.json"),
        radius: 16.0,
        card_radius: 14.0,
        is_aurora: true,
        ..SYSTEM
    },
    Style {
        id: "brutalist",
        name: "Brutalist",
        text: include_str!("../../src/themes/brutalist/theme.json"),
        radius: 0.0,
        card_radius: 0.0,
        font: SANS,
        meter: Meter::Blocks { gap: 3.0, height: 10.0, radius: 0.0 },
        is_brutal: true,
        ..SYSTEM
    },
    Style {
        id: "glyph",
        name: "Glyph",
        text: include_str!("../../src/themes/glyph/theme.json"),
        radius: 18.0,
        card_radius: 0.0,
        meter: Meter::Pearls,
        is_glyph: true,
        ..SYSTEM
    },
    Style {
        id: "compact-strip",
        name: "Compact Strip",
        text: include_str!("../../src/themes/compact-strip/theme.json"),
        radius: 6.0,
        card_radius: 0.0,
        font: MONO,
        meter: Meter::Blocks { gap: 1.0, height: 5.0, radius: 1.0 },
        is_strip: true,
        ..SYSTEM
    },
    Style {
        id: "circular-rings",
        name: "Circular Rings",
        text: include_str!("../../src/themes/circular-rings/theme.json"),
        radius: 18.0,
        card_radius: 14.0,
        font: SANS,
        meter: Meter::Blocks { gap: 2.0, height: 6.0, radius: 3.0 },
        is_ringed: true,
        ..SYSTEM
    },
    Style {
        id: "reactor",
        name: "Reactor",
        text: include_str!("../../src/themes/reactor/theme.json"),
        radius: 4.0,
        card_radius: 0.0,
        font: MONO,
        meter: Meter::Blocks { gap: 2.0, height: 7.0, radius: 0.0 },
        is_hud: true,
        ..SYSTEM
    },
];

/// The chosen theme, or System for those that are not drawn yet.
pub fn style(settings: &Object) -> &'static Style {
    THEMES.iter().find(|theme| settings.text("theme") == Some(theme.id)).unwrap_or(&THEMES[0])
}

pub const DOT_COUNTS: [i32; 3] = [10, 20, 30];

/// How many blocks or dots a meter has; other values mean the default.
pub fn dot_count(settings: &Object) -> i32 {
    let wanted = plain_number(settings.field("dotCount"));
    DOT_COUNTS.into_iter().find(|count| wanted == Some(f64::from(*count))).unwrap_or(20)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_themes_and_counts_fall_back() {
        let settings = Object::new().with("theme", "someday").with("dotCount", 15);
        assert_eq!((style(&settings).id, dot_count(&settings)), ("system", 20));
        let settings = Object::new().with("theme", "terminal").with("dotCount", 30);
        assert_eq!((style(&settings).id, dot_count(&settings)), ("terminal", 30));
    }
}
