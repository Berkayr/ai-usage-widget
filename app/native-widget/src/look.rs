//! Colors and surfaces of the chosen theme, computed as `appearance.js`, `identity.js` and the theme's CSS do.

use quotacore::json::{Object, Value, parse};
use quotacore::value::plain_number;
use slint::Color;

use crate::Theme;
use crate::desktop::Desktop;
use crate::style::{Meter, Style, style};

/// Names of the palettes by id: those of the theme, never none, then those of the user.
pub fn palettes(settings: &Object, theme: &Style) -> Vec<(String, String)> {
    let manifest = parse(theme.text).unwrap_or(Value::Null);
    let of_theme = manifest.field("palettes").as_object().cloned().unwrap_or_default();
    let mut all: Vec<(String, String)> =
        of_theme.iter().map(|(id, palette)| (id.to_owned(), palette.text("name").unwrap_or(id).to_owned())).collect();
    if all.is_empty() {
        all.push(("default".into(), "Default".into()));
    }
    let own = settings.field("userPalettes").objects().filter_map(|palette| {
        let id = palette.text("id")?;
        Some((id.to_owned(), palette.text("name").unwrap_or(id).to_owned()))
    });
    all.extend(own);
    all
}

const TOKENS: [&str; 11] = [
    "bgWidget",
    "bgCard",
    "bgTrackOff",
    "textPrimary",
    "textSecondary",
    "textMuted",
    "border",
    "accent",
    "severityNormal",
    "severityWarning",
    "severityDanger",
];
/// One seed per provider, in the order of `model::NAMES`.
const ON_LIGHT: [u32; 12] =
    [0xa44325, 0x00745c, 0x245acb, 0x8a309d, 0x725600, 0x006b82, 0xac245e, 0x694b2d, 0x1e5a1e, 0x3c1e87, 0x960f2d, 0x2d3c3c];
const ON_DARK: [u32; 12] =
    [0xf09a75, 0x56d6ac, 0x78aaff, 0xdd96eb, 0xdac04d, 0x57d6ee, 0xff85af, 0xffc378, 0x96e196, 0xa596ff, 0xf0a5a5, 0x96f0e1];
const BLACK: Color = rgb(0);
const WHITE: Color = rgb(0xffffff);

const fn rgb(value: u32) -> Color {
    Color::from_argb_encoded(0xff00_0000 | value)
}

pub fn hex(color: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", color.red(), color.green(), color.blue())
}

/// `#rgb`, `#rrggbb`, or `#rrggbbaa` laid over `paper`.
pub fn parse_color(text: &str, paper: Color) -> Option<Color> {
    let digits = text.strip_prefix('#').filter(|digits| digits.bytes().all(|digit| digit.is_ascii_hexdigit()))?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        3 => Some(rgb(((value >> 8) * 0x11_0000) + ((value >> 4 & 15) * 0x1100) + ((value & 15) * 0x11))),
        6 => Some(rgb(value)),
        8 => Some(mix(rgb(value >> 8), paper, (value & 255) as f32 / 255.0)),
        _ => None,
    }
}

/// `weight` of `color`, the rest from `other`.
fn mix(color: Color, other: Color, weight: f32) -> Color {
    let channel = |a: u8, b: u8| (f32::from(a) * weight + f32::from(b) * (1.0 - weight)).round() as u8;
    Color::from_rgb_u8(
        channel(color.red(), other.red()),
        channel(color.green(), other.green()),
        channel(color.blue(), other.blue()),
    )
}

/// `filter: saturate()` with this amount.
fn saturate_by(color: Color, amount: f32) -> Color {
    let [red, green, blue] = [color.red(), color.green(), color.blue()].map(f32::from);
    let gray = (1.0 - amount) * (0.213 * red + 0.715 * green + 0.072 * blue);
    let channel = |value: f32| (gray + amount * value).round() as u8;
    Color::from_argb_u8(color.alpha(), channel(red), channel(green), channel(blue))
}

/// What calm meters have.
fn saturate(color: Color) -> Color {
    saturate_by(color, 0.55)
}

fn luminance(color: Color) -> f32 {
    let linear = |value: u8| {
        let value = f32::from(value) / 255.0;
        if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * linear(color.red()) + 0.7152 * linear(color.green()) + 0.0722 * linear(color.blue())
}

fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The color moved towards black or white until it can be read on the background.
fn readable(color: Color, background: Color, ratio: f32) -> Color {
    let target = if luminance(background) > 0.179 { BLACK } else { WHITE };
    let steps = (0..=100).map(|step| mix(color, target, 1.0 - step as f32 / 100.0));
    steps.into_iter().find(|candidate| contrast(*candidate, background) >= ratio).unwrap_or(target)
}

/// What the widget is painted on. Lengths are design pixels.
#[derive(Clone, Copy, Default)]
pub struct Surface {
    pub fill: Color,
    pub radius: f32,
    /// The outermost pixels, and how many.
    pub line: Color,
    pub thickness: f32,
    pub glass: Option<Glass>,
    pub curtain: Option<Lights>,
    /// The color of light on a screen with scan lines.
    pub screen: Option<Color>,
}

/// What the northern lights of the Aurora theme depend on.
#[derive(Clone, Copy)]
pub struct Lights {
    pub accent: Color,
    pub is_dark: bool,
}

/// Light on a sheet of glass: a sweep from the corner, and a rim inside the line.
#[derive(Clone, Copy)]
pub struct Glass {
    pub sweep: Color,
    pub rim: [Color; 3],
}

pub struct Look {
    is_dark: bool,
    is_mono: bool,
    is_glass: bool,
    style: &'static Style,
    text: Color,
    secondary: Color,
    muted: Color,
    chrome: Color,
    chrome_muted: Color,
    card: Color,
    track: Color,
    border: Color,
    accent: Color,
    line: Color,
    /// Ink for normal, warning and danger, and the fill of their meters.
    ink: [Color; 3],
    meter: [Color; 3],
    edges: [Color; 12],
    /// Below the dots of a meter, or around a soft one.
    rail: Color,
    /// Fills of meters at normal use, where the provider decides them.
    tints: Option<[Color; 3]>,
    /// The start of each meter's gradient, and the middle of the normal one.
    ribbon: [Color; 4],
    pub surface: Surface,
}

struct Palette {
    colors: [Color; 11],
}

impl Palette {
    fn of(theme: &Value, settings: &Object, is_dark: bool) -> Self {
        let mode = if is_dark { "dark" } else { "light" };
        let palettes = theme.field("palettes").as_object().cloned().unwrap_or_default();
        let name = settings.text("palette").unwrap_or("default");
        let user = settings.field("userPalettes").objects().find(|palette| palette.text("id") == Some(name));
        let chosen = user.or_else(|| palettes.field(name).as_object());
        let first = || palettes.iter().next().and_then(|(_, palette)| palette.as_object());
        let palette = chosen.or_else(first).cloned().unwrap_or_default();
        let shade = palette.field(mode).as_object().cloned().unwrap_or_default();
        let paper = if is_dark { BLACK } else { WHITE };
        let read = |token: &str, paper| {
            let text = shade.text(token).or_else(|| palette.text(token));
            text.and_then(|text| parse_color(text, paper)).unwrap_or(paper)
        };
        let paper = read(TOKENS[0], paper);
        Self { colors: TOKENS.map(|token| read(token, paper)) }
    }
}

impl Look {
    /// The look of the widget.
    pub fn of(settings: &Object, desktop: &Desktop) -> Self {
        let mut look = Self::base(settings, desktop);
        let is_calm = !matches!(settings.text("colorMode"), Some("vivid" | "mono"));
        let opacity = look.surface.fill.alpha() as f32 / 255.0;
        if look.is_mono {
            look.mono(opacity);
        } else if look.is_glass {
            look.glass(is_calm, opacity);
        } else if look.style.id == "system" {
            look.system(is_calm);
        } else {
            look.plain(is_calm);
        }
        look
    }

    /// The accent and the background.
    pub fn main_colors(&self) -> (Color, Color) {
        (self.accent, self.surface.fill)
    }

    /// The same colors on a solid surface, for windows that open on request.
    pub fn solid(settings: &Object, desktop: &Desktop) -> Self {
        let mut look = Self::base(settings, desktop);
        look.is_glass = false;
        if look.is_mono {
            look.mono(1.0);
        }
        let fill = look.surface.fill.with_alpha(1.0);
        look.surface = Surface { fill, radius: 16.0, line: look.border, thickness: 1.0, glass: None, ..Surface::default() };
        look
    }

    /// The colors of the theme. The desktop decides what the settings leave open.
    fn base(settings: &Object, desktop: &Desktop) -> Self {
        let theme = style(settings);
        let manifest = parse(theme.text).unwrap_or(Value::Null);
        let is_dark = match settings.text("appearance") {
            Some("dark") => true,
            Some("light") => false,
            _ => desktop.is_dark == Some(true),
        };
        let is_mono = settings.text("colorMode") == Some("mono");
        let is_calm = !is_mono && settings.text("colorMode") != Some("vivid");
        let palette = Palette::of(&manifest, settings, is_dark);
        let [widget, card, track, primary, secondary, muted, border, accent, normal, warning, danger] = palette.colors;
        let chosen = |key: &str| settings.text(key).and_then(|text| parse_color(text, WHITE));
        let background = chosen("background").unwrap_or(widget);
        let is_native = theme.id == "system" && matches!(settings.text("palette"), None | Some("default"));
        let accent = chosen("accent").or(desktop.accent.filter(|_| is_native)).unwrap_or(accent);
        let neutral = if is_dark { rgb(0xe0e3e7) } else { rgb(0x292d32) };
        let calm = |color: Color| if is_calm { mix(color, neutral, 0.25) } else { color };
        let calm_level = |dark: u32, light: u32| readable(rgb(if is_dark { dark } else { light }), card, 5.0);
        let text = readable(calm(primary), card, 5.0);
        let ink = match is_calm {
            true => [text, calm_level(0xc6ab7d, 0x805c29), calm_level(0xd29898, 0x99494b)],
            false => [normal, warning, danger],
        };
        let seeds = if luminance(background) > 0.179 { ON_LIGHT } else { ON_DARK };
        let edges = std::array::from_fn(|index| {
            let own = settings.field("providerColors").text(crate::model::NAMES[index].0);
            own.and_then(|text| parse_color(text, WHITE)).unwrap_or_else(|| readable(rgb(seeds[index]), background, 4.7))
        });
        let percent = |key: &str| plain_number(settings.field(key)).unwrap_or(100.0).clamp(0.0, 100.0) as f32 / 100.0;
        let opacity = percent("widgetOpacity") * percent("backgroundOpacity");
        Self {
            is_dark,
            is_mono,
            is_glass: theme.id == "liquid-glass",
            style: theme,
            text,
            secondary: readable(calm(secondary), card, 5.0),
            muted: readable(calm(muted), card, 5.0),
            chrome: readable(calm(primary), background, 5.0),
            chrome_muted: readable(calm(muted), background, 5.0),
            card,
            track,
            border,
            accent,
            line: border,
            ink,
            meter: ink,
            edges,
            rail: track,
            tints: None,
            ribbon: [Color::default(); 4],
            surface: Surface {
                fill: background.with_alpha(opacity),
                radius: theme.radius,
                line: border,
                glass: None,
                thickness: 1.0,
                ..Surface::default()
            },
        }
    }

    fn mono(&mut self, opacity: f32) {
        let pick = |dark: u32, light: u32| rgb(if self.is_dark { dark } else { light });
        let (paper, ink) = (pick(0, 0xffffff), pick(0xffffff, 0));
        (self.card, self.track) = (paper, pick(0x333333, 0xdddddd));
        (self.text, self.chrome) = (ink, ink);
        (self.secondary, self.muted, self.chrome_muted) =
            (pick(0xcccccc, 0x333333), pick(0xaaaaaa, 0x555555), pick(0xaaaaaa, 0x555555));
        (self.border, self.line) = (pick(0x777777, 0x888888), pick(0x777777, 0x888888));
        (self.ink, self.meter, self.accent) = ([ink; 3], [ink; 3], ink);
        self.rail = self.track;
        self.surface = Surface {
            fill: paper.with_alpha(opacity),
            radius: self.style.radius,
            line: self.border,
            thickness: 1.0,
            glass: None,
            ..Surface::default()
        };
    }

    /// Themes that take all their colors from the palette.
    fn plain(&mut self, is_calm: bool) {
        let filter = |color| saturate_by(color, if is_calm { 0.55 } else { 1.5 });
        if is_calm {
            self.accent = self.text;
        }
        if self.style.is_prompt {
            (self.border, self.line, self.surface.line) = (self.accent, self.accent, self.accent);
        }
        if let Meter::Dots = self.style.meter {
            self.border = mix(self.secondary, self.border, 0.55);
            self.rail = filter(mix(self.secondary, self.card, 0.22));
            self.track = mix(self.secondary, self.card, 0.38);
        }
        // Calm meters let the card shine through, but dots only where nothing is wrong.
        let is_faint = |level: usize| is_calm && (level == 0 || !matches!(self.style.meter, Meter::Dots));
        let opacity = [0, 1, 2].map(|level| if is_faint(level) && !self.style.is_solid() { 0.85 } else { 1.0 });
        self.meter = std::array::from_fn(|level| filter(mix(self.ink[level], self.card, opacity[level])));
        self.track = filter(self.track);
        if self.style.is_round {
            self.surface.line = self.surface.fill;
        }
        if self.style.is_soft {
            self.soft(is_calm);
        }
        if self.style.is_brutal {
            self.surface.thickness = 2.0;
        }
        if self.style.is_glyph {
            self.edges = [self.text; 12];
        }
        if self.style.is_hud {
            self.track = self.track.with_alpha(0.85);
            self.line = mix(self.accent, self.border, 0.5);
            self.surface.line = mix(self.accent, self.border, 0.55);
            self.surface.screen = Some(self.accent);
        }
        if self.style.is_aurora {
            self.aurora(is_calm);
        }
    }

    fn aurora(&mut self, is_calm: bool) {
        let filter = |color| if is_calm { saturate(color) } else { saturate_by(color, 1.5) };
        let colors = if self.is_dark { [0x2dd4bf, 0x4ade80, 0xc084fc] } else { [0x0c786f, 0x107a37, 0x7c3aed] };
        let [start, middle, end] = colors.map(|color| filter(rgb(color)));
        let warning = filter(mix(self.ink[1], rgb(0x2dd4bf), 0.78));
        let danger = filter(mix(self.ink[2], rgb(0xc084fc), 0.8));
        self.ribbon = [start, warning, danger, middle];
        self.meter[0] = end;
        self.track = self.track.with_alpha(0.72);
        self.line = self.accent.with_alpha(0.24);
        self.surface.line = mix(self.accent, self.border, 0.32);
        self.surface.curtain = Some(Lights { accent: self.accent, is_dark: self.is_dark });
    }

    /// The meters of Pastel Pink. Its gradients are so slight that their middle stands for them.
    fn soft(&mut self, is_calm: bool) {
        let filter = |color| saturate_by(color, if is_calm { 0.8 } else { 1.5 });
        let tone = |color: u32| filter(mix(rgb(color), WHITE, if self.is_dark { 0.68 } else { 1.0 }));
        self.tints = Some([0xca4b90, 0xce4e76, 0xba419e].map(tone));
        let warning = rgb(if self.is_dark { 0xeabd70 } else { 0xae7504 });
        (self.meter[1], self.meter[2]) = (filter(warning), tone(0xcf4e50));
        let (track, rail) = if self.is_dark { (0x281524, 0x955f82) } else { (0xffffff, 0xbc779c) };
        (self.track, self.rail) = (filter(rgb(track)), filter(rgb(rail)));
        // Only a slight glow marks the edge of a card.
        self.line = self.accent.with_alpha(0.12);
    }

    fn system(&mut self, is_calm: bool) {
        let accent = self.accent;
        self.ink[0] = accent;
        self.meter = self.ink;
        if self.is_dark {
            // The accent can be darker than the dark track.
            self.meter[0] = mix(accent, WHITE, 0.46);
        } else if !is_calm {
            self.meter[0] = mix(accent, BLACK, 0.94);
        }
        if is_calm {
            // Calm meters let the track shine through, except where that would hide a warning.
            let opacity = [0.85, 0.85, if self.is_dark { 1.0 } else { 0.85 }];
            self.meter = std::array::from_fn(|level| saturate(mix(self.meter[level], self.track, opacity[level])));
            self.track = saturate(self.track);
        }
    }

    fn glass(&mut self, is_calm: bool, opacity: f32) {
        let translucent =
            |value: u32, alpha: u8| Color::from_argb_u8(alpha, (value >> 16) as u8, (value >> 8) as u8, value as u8);
        let (fill, rim, sweep, weight);
        if self.is_dark {
            (self.text, self.secondary) = (rgb(0xf7f9ff), rgb(0xe0e6f0));
            (fill, self.track) = (rgb(0x181c24).with_alpha(0.72 * opacity), rgb(0x181c24).with_alpha(0.77));
            self.line = translucent(0xffffff, 0x30);
            (rim, sweep, weight) = ([0x9e, 0x14, 0x20].map(|alpha| translucent(0xffffff, alpha)), 0x0a, 0.25);
        } else {
            (self.text, self.secondary) = (rgb(0x141822), rgb(0x344052));
            (fill, self.track) = (WHITE.with_alpha(0.78 * opacity), rgb(0xf7f9fc).with_alpha(0.9));
            self.line = translucent(0x182840, 0x24);
            rim = [translucent(0xffffff, 0xfa), translucent(0xffffff, 0x14), translucent(0x182840, 0x30)];
            (sweep, weight) = (0x18, 0.65);
        }
        self.meter = [self.accent, self.ink[1], self.ink[2]];
        if is_calm {
            self.meter = self.meter.map(saturate);
            self.track = saturate(self.track);
        }
        self.ink = self.ink.map(|ink| mix(ink, self.text, weight));
        (self.muted, self.chrome, self.chrome_muted) = (self.secondary, self.text, self.secondary);
        let glass = Glass { sweep: translucent(0xffffff, sweep), rim };
        self.surface = Surface { fill, radius: 22.0, line: self.line, thickness: 1.0, glass: Some(glass), ..Surface::default() };
    }

    /// The color that tells this provider apart.
    pub fn edge(&self, provider: usize) -> Color {
        self.edges[provider % self.edges.len()]
    }

    /// The fill of this provider's meters at normal use, or transparent for the usual one.
    pub fn tint(&self, provider: usize) -> Color {
        self.tints.map_or(Color::default(), |tints| tints.get(provider).copied().unwrap_or(tints[0]))
    }

    /// The color of one series in a chart.
    pub fn series(&self, index: usize) -> Color {
        if self.is_mono { self.text } else { self.edge(index) }
    }

    pub fn accent(&self) -> Color {
        self.accent
    }

    pub fn border(&self) -> Color {
        self.border
    }

    pub fn text(&self) -> Color {
        self.text
    }

    pub fn apply(&self, theme: &Theme) {
        theme.set_text(self.text);
        theme.set_secondary(self.secondary);
        theme.set_muted(self.muted);
        theme.set_chrome(self.chrome);
        theme.set_chrome_muted(self.chrome_muted);
        theme.set_card(self.card);
        theme.set_solid(self.surface.fill.with_alpha(1.0));
        theme.set_track(self.track);
        theme.set_border(self.border);
        theme.set_line(self.line);
        theme.set_accent(self.accent);
        theme.set_normal(self.ink[0]);
        theme.set_warning(self.ink[1]);
        theme.set_danger(self.ink[2]);
        theme.set_meter_normal(self.meter[0]);
        theme.set_meter_warning(self.meter[1]);
        theme.set_meter_danger(self.meter[2]);
        theme.set_name(self.style.id.replace('-', " ").to_uppercase().into());
        theme.set_font(self.style.font.into());
        theme.set_card_radius(self.style.card_radius);
        theme.set_window_radius(self.surface.radius);
        theme.set_is_prompt(self.style.is_prompt);
        theme.set_is_open(self.style.is_open);
        theme.set_is_header_ruled(self.style.is_header_ruled);
        theme.set_is_paired(self.style.is_paired);
        theme.set_is_boxed(self.style.is_boxed);
        theme.set_is_device(self.style.is_device);
        theme.set_is_round(self.style.is_round);
        theme.set_is_soft(self.style.is_soft);
        theme.set_is_table(self.style.is_table);
        theme.set_is_banded(self.style.is_banded);
        theme.set_is_aurora(self.style.is_aurora && !self.is_mono);
        theme.set_is_airy(self.style.is_aurora);
        theme.set_is_dark(self.is_dark);
        theme.set_ribbon_normal(self.ribbon[0]);
        theme.set_ribbon_warning(self.ribbon[1]);
        theme.set_ribbon_danger(self.ribbon[2]);
        theme.set_ribbon_middle(self.ribbon[3]);
        theme.set_is_brutal(self.style.is_brutal);
        theme.set_is_glyph(self.style.is_glyph);
        theme.set_is_strip(self.style.is_strip);
        theme.set_is_ringed(self.style.is_ringed);
        theme.set_is_hud(self.style.is_hud);
        if let Meter::Blocks { gap, height, radius } = self.style.meter {
            theme.set_block_gap(gap);
            theme.set_block_height(height);
            theme.set_block_radius(radius);
        }
        theme.set_is_spread(matches!(self.style.meter, Meter::Blocks { .. }));
        theme.set_is_segmented(!matches!(self.style.meter, Meter::Bar));
        theme.set_is_dotted(matches!(self.style.meter, Meter::Dots));
        theme.set_is_mono(self.is_mono);
        theme.set_rail(self.rail);
        theme.set_is_ruled(self.is_glass);
        theme.set_has_gloss(self.is_glass && !self.is_mono);
        theme.set_has_footer(!self.is_glass && !self.style.is_round);
        theme.set_number_factor(match self.style {
            _ if self.is_glass => 1.5,
            Style { is_table: true, .. } | Style { is_strip: true, .. } => 0.75,
            Style { is_brutal: true, .. } => 1.1,
            Style { is_glyph: true, .. } => 1.8,
            Style { is_banded: true, .. } | Style { is_aurora: true, .. } | Style { is_ringed: true, .. } => 0.8,
            _ => 1.0,
        });
        theme.set_number_weight(match self.style {
            _ if self.is_glass => 500,
            Style { is_soft: true, .. } | Style { is_aurora: true, .. } => 500,
            Style { is_brutal: true, .. } => 900,
            Style { is_glyph: true, .. } => 400,
            Style { is_ringed: true, .. } | Style { is_hud: true, .. } => 700,
            Style { is_round: true, .. } | Style { is_banded: true, .. } | Style { is_strip: true, .. } => 700,
            _ => 600,
        });
        theme.set_number_spacing(match self.style {
            _ if self.is_glass => -0.045,
            Style { is_brutal: true, .. } | Style { is_hud: true, .. } => -0.02,
            _ => 0.0,
        });
        theme.set_text_weight(if self.is_glass { 500 } else { 400 });
        theme.set_meter_height(match self.style {
            Style { is_table: true, .. } => 3.0,
            Style { is_banded: true, .. } | Style { is_aurora: true, .. } => 7.0,
            Style { is_soft: true, .. } => 6.0,
            _ if self.is_glass => 6.0,
            _ => 8.0,
        });
        theme.set_meter_radius(match self.style {
            Style { is_table: true, .. } => 0.0,
            _ if self.style.is_solid() => 4.0,
            _ => 3.0,
        });
        theme.set_marker_width(if self.is_glass || self.style.is_solid() { 1.0 } else { 2.0 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(color: Color) -> String {
        super::hex(color).split_off(1)
    }

    fn look(theme: &str, appearance: &str) -> Look {
        let settings = Object::new().with("theme", theme).with("appearance", appearance).with("palette", "neutral");
        Look::of(&settings, &Desktop::default())
    }

    // Expected colors were read from the web widget with getComputedStyle.
    #[test]
    fn matches_the_colors_of_the_web_widget() {
        let glass = look("liquid-glass", "dark");
        assert_eq!((hex(glass.text), hex(glass.secondary)), ("f7f9ff".into(), "e0e6f0".into()));
        assert_eq!(glass.ink.map(hex), ["f3f5fa", "ebe6df", "eee1e5"]);
        let system = look("system", "dark");
        assert_eq!([system.text, system.secondary, system.muted].map(hex), ["e5e8ec", "d4dae1", "ced4db"]);
        assert_eq!(hex(system.ink[1]), "c6ab7d");
    }

    #[test]
    fn reads_every_way_to_write_a_color() {
        let read = |text| parse_color(text, WHITE).map(hex);
        assert_eq!(read("#1af").as_deref(), Some("11aaff"));
        assert_eq!(read("#00000080").as_deref(), Some("7f7f7f"));
        for text in ["", "red", "#+12345", "#12", "#é1"] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn settings_choose_the_palette_and_colors() {
        let palette =
            r##"{"theme":"system","palette":"user-a","userPalettes":[{"id":"user-a","light":{"bgWidget":"#010203"}}]}"##;
        let settings = parse(palette).unwrap().as_object().unwrap().clone();
        assert_eq!(hex(Look::of(&settings, &Desktop::default()).surface.fill), "010203");
        let settings = settings.with("background", "#040506").with("backgroundOpacity", 50);
        let fill = Look::of(&settings, &Desktop::default()).surface.fill;
        assert_eq!((hex(fill), fill.alpha()), ("040506".into(), 127));
        assert_eq!(
            Look::of(&settings.with("colorMode", "mono"), &Desktop { is_dark: Some(true), accent: None }).ink.map(hex),
            ["ffffff"; 3]
        );
    }
}
