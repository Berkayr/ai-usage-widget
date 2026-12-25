//! The surface the widget is drawn on. Slint has no translucent sheet with a lit rim, so it draws the
//! contents on nothing, and this puts the surface below them.

use slint::Color;
use slint::platform::software_renderer::{PremultipliedRgbaColor, TargetPixel};

use crate::curtain::{Curtain, Screen};
use crate::look::{Glass, Surface};

/// Premultiplied `ARGB8888` as Wayland stores it: a little-endian word.
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(transparent)]
pub struct Pixel([u8; 4]);

impl TargetPixel for Pixel {
    fn blend(&mut self, color: PremultipliedRgbaColor) {
        let rest = u16::from(u8::MAX - color.alpha);
        for (below, above) in self.0.iter_mut().zip([color.blue, color.green, color.red, color.alpha]) {
            *below = (u16::from(*below) * rest / 255) as u8 + above;
        }
    }
    fn from_rgb(red: u8, green: u8, blue: u8) -> Self {
        Self([blue, green, red, u8::MAX])
    }
    fn background() -> Self {
        Self([0; 4])
    }
}

/// Premultiplied blue, green, red and alpha from 0 to 1.
#[derive(Clone, Copy, Default)]
pub struct Ink(pub [f32; 4]);

impl Ink {
    pub fn of(color: Color) -> Self {
        Self([color.blue(), color.green(), color.red(), 255].map(|channel| f32::from(channel) / 255.0))
            .faded(f32::from(color.alpha()) / 255.0)
    }

    pub fn faded(self, weight: f32) -> Self {
        Self(self.0.map(|channel| channel * weight))
    }

    pub fn over(self, below: Self) -> Self {
        let rest = 1.0 - self.0[3];
        Self(std::array::from_fn(|index| self.0[index] + below.0[index] * rest))
    }

    pub fn toward(self, other: Self, weight: f32) -> Self {
        Self(std::array::from_fn(|index| self.0[index] + (other.0[index] - self.0[index]) * weight))
    }
}

/// How far a point is outside a rounded box around the origin; negative inside.
fn distance(x: f32, y: f32, half: (f32, f32), radius: f32) -> f32 {
    let (x, y) = (x.abs() - half.0 + radius, y.abs() - half.1 + radius);
    x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - radius
}

/// The part of a blurred edge that is still covered this many standard deviations inside it.
pub fn falloff(deviations: f32) -> f32 {
    // A logistic curve stays within 1% of the normal distribution.
    1.0 / (1.0 + (-1.702 * deviations).exp())
}

/// A piece of a surface: its place in logical pixels, and its corners in design pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
    pub radius: f32,
}

impl Part {
    pub fn times(&self, scale: u32) -> Self {
        let [left, top, width, height] = [self.left, self.top, self.width, self.height].map(|side| side * scale);
        Self { left, top, width, height, radius: self.radius }
    }
}

/// `stride` is the width of all pixels, and `scale` the number of pixels in a design pixel.
pub fn surface_below(pixels: &mut [Pixel], stride: usize, part: &Part, surface: &Surface, scale: f32) {
    let [left, top, width, height] = [part.left, part.top, part.width, part.height].map(|side| side as usize);
    let half = (width as f32 / 2.0, height as f32 / 2.0);
    let radius = (surface.radius * scale).min(half.0).min(half.1);
    let line_width = (surface.thickness * scale).max(1.0);
    let (fill, line) = (Ink::of(surface.fill), Ink::of(surface.line));
    let light = surface.glass.map(|glass| Light::new(&glass, scale, (width as f32, height as f32)));
    let curtain = surface.curtain.map(|light| Curtain::new(light.accent, light.is_dark, (width as f32, height as f32)));
    let screen = surface.screen.map(|light| Screen::new(light, (width as f32, height as f32), scale));
    let rows = pixels.chunks_exact_mut(stride).skip(top).take(height);
    let rows = rows.filter_map(|row| row.get_mut(left..left + width));
    for (row, pixels) in rows.enumerate() {
        let y = row as f32 + 0.5;
        for (column, pixel) in pixels.iter_mut().enumerate() {
            let x = column as f32 + 0.5;
            let outside = distance(x - half.0, y - half.1, half, radius);
            let coverage = (0.5 - outside).clamp(0.0, 1.0);
            if coverage == 0.0 {
                *pixel = Pixel::background();
                continue;
            }
            // The share of the pixel that is further than this many lines inside the edge.
            let within = |lines: f32, outside: f32| (0.5 - outside - lines * line_width).clamp(0.0, 1.0);
            let mut ink = fill;
            if let Some(curtain) = &curtain {
                // As translucent as the surface itself.
                ink = curtain.at(x, y).faded(fill.0[3]).over(ink);
            }
            if let Some(screen) = &screen {
                ink = screen.at(x, y).faded(fill.0[3]).over(ink);
            }
            if let Some(light) = &light {
                ink = light.sweep(x, y).over(ink);
                let inner = within(1.0, outside);
                if inner > 0.0 {
                    ink = light.shadow(x, y).faded(inner).over(ink);
                    let shifted = distance(x - line_width - half.0, y - line_width - half.1, half, radius);
                    ink = light.highlight.faded((inner - within(1.0, shifted)).max(0.0)).over(ink);
                }
                ink = line.faded(1.0 - inner).over(ink);
                ink = light.rim(x, y).faded(inner - within(2.0, outside)).over(ink);
            } else {
                ink = line.faded(1.0 - within(1.0, outside)).over(ink);
            }
            let above = Ink(pixel.0.map(|channel| f32::from(channel) / 255.0));
            // Adding half rounds to the nearest value.
            *pixel = Pixel(above.over(ink).faded(coverage).0.map(|channel| (channel * 255.0 + 0.5) as u8));
        }
    }
}

/// `box-shadow`, sweep and rim of the Liquid Glass theme.
struct Light {
    size: (f32, f32),
    scale: f32,
    sweep: Ink,
    rim: [Ink; 3],
    highlight: Ink,
    shade: Ink,
}

impl Light {
    fn new(glass: &Glass, scale: f32, size: (f32, f32)) -> Self {
        Self {
            size,
            scale,
            sweep: Ink::of(glass.sweep),
            rim: glass.rim.map(Ink::of),
            highlight: Ink::of(Color::from_argb_u8(0x30, 255, 255, 255)),
            shade: Ink::of(Color::from_argb_u8(0x30, 0, 0, 0)),
        }
    }

    /// The position along a gradient from the top left to the bottom right corner.
    fn diagonal(&self, x: f32, y: f32) -> f32 {
        (x + y) / (self.size.0 + self.size.1)
    }

    fn sweep(&self, x: f32, y: f32) -> Ink {
        self.sweep.faded((1.0 - self.diagonal(x, y) / 0.45).max(0.0))
    }

    fn rim(&self, x: f32, y: f32) -> Ink {
        let at = self.diagonal(x, y);
        let [start, middle, end] = self.rim;
        if at < 0.48 { start.toward(middle, at / 0.48) } else { middle.toward(end, (at - 0.48) / 0.52) }
    }

    /// `inset 0 -10px 20px -12px`: a lit hole, blurred by 10 pixels, that leaves the lower edge in the shade.
    fn shadow(&self, x: f32, y: f32) -> Ink {
        let lit = |inside: f32, spread: f32| falloff((inside / self.scale + spread) / 10.0);
        let across = lit(x, 12.0) * lit(self.size.0 - x, 12.0);
        let down = lit(y, 22.0) * lit(self.size.1 - y, 2.0);
        self.shade.faded(1.0 - across * down)
    }
}

/// The rows of a rounded box as `(left, top, width)`, for the part of the desktop to blur.
pub fn rounded_rows(width: i32, height: i32, radius: f32) -> impl Iterator<Item = (i32, i32, i32)> {
    let radius = radius.min(width.min(height) as f32 / 2.0);
    (0..height).filter_map(move |row| {
        let y = row as f32 + 0.5;
        let from_center = y - y.clamp(radius, height as f32 - radius);
        let inset = radius - (radius * radius - from_center * from_center).max(0.0).sqrt();
        let left = (inset - 0.5).ceil().max(0.0) as i32;
        (width > 2 * left).then_some((left, row, width - 2 * left))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contents_stay_above_the_surface() {
        let surface = Surface { fill: Color::from_argb_u8(128, 255, 0, 0), radius: 4.0, thickness: 1.0, ..Surface::default() };
        let mut pixels = [Pixel::background(); 256];
        pixels[8 * 16 + 8] = Pixel::from_rgb(1, 2, 3);
        surface_below(&mut pixels, 16, &Part { width: 16, height: 16, ..Part::default() }, &surface, 1.0);
        assert_eq!(pixels[0].0, [0; 4]);
        assert_eq!(pixels[8 * 16 + 8].0, [3, 2, 1, 255]);
        assert_eq!(pixels[8 * 16 + 9].0, [0, 0, 128, 128]);
    }

    #[test]
    fn blurs_only_below_the_rounded_surface() {
        let rows: Vec<_> = rounded_rows(20, 10, 4.0).collect();
        assert_eq!((rows.len(), rows[0], rows[5], rows[9]), (10, (2, 0, 16), (0, 5, 20), (2, 9, 16)));
    }
}
