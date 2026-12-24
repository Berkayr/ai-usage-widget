//! Light behind the cards of the Aurora and Reactor themes: the gradients of their CSS, one over the other.

use slint::Color;

use crate::paint::{Ink, falloff};

/// Colors and their positions from 0 to 1; what is outside takes the color at the end.
struct Stops<const N: usize>([(f32, Ink); N]);

impl<const N: usize> Stops<N> {
    fn at(&self, position: f32) -> Ink {
        for pair in self.0.windows(2) {
            let ((start, from), (end, to)) = (pair[0], pair[1]);
            if position < end {
                return from.toward(to, ((position - start) / (end - start)).max(0.0));
            }
        }
        self.0[N - 1].1
    }
}

/// An ellipse of light. Its center and radius are shares of the size.
struct Glow {
    center: (f32, f32),
    radius: (f32, f32),
    stops: Stops<3>,
}

impl Glow {
    fn at(&self, x: f32, y: f32) -> Ink {
        self.stops.at(((x - self.center.0) / self.radius.0).hypot((y - self.center.1) / self.radius.1))
    }
}

pub struct Curtain {
    size: (f32, f32),
    fan: Stops<5>,
    glows: Vec<Glow>,
}

impl Curtain {
    pub fn new(accent: Color, is_dark: bool, size: (f32, f32)) -> Self {
        let ink = |red, green, blue, weight| Ink::of(Color::from_rgb_u8(red, green, blue)).faded(weight);
        let none = Ink::default();
        let turn = |degrees: f32| degrees / 360.0;
        let glow = |center, radius, stops| Glow { center, radius, stops: Stops(stops) };
        let (teal, violet) = ((0.14, 0.10), (0.88, 0.18));
        let (fan, glows) = if is_dark {
            let glows = vec![
                glow(teal, (1.15, 0.6), [(0.0, ink(45, 212, 191, 0.22)), (0.46, ink(52, 211, 153, 0.1)), (0.76, none)]),
                glow(violet, (1.1, 0.62), [(0.0, ink(192, 132, 252, 0.22)), (0.48, ink(99, 102, 241, 0.11)), (0.78, none)]),
                glow((0.5, 0.98), (0.95, 0.5), [(0.0, Ink::of(accent).faded(0.15)), (0.72, none), (1.0, none)]),
            ];
            ([ink(45, 212, 191, 0.16), ink(74, 222, 128, 0.13), ink(192, 132, 252, 0.18)], glows)
        } else {
            let glows = vec![
                glow(teal, (1.15, 0.6), [(0.0, ink(45, 212, 191, 0.18)), (0.72, none), (1.0, none)]),
                glow(violet, (1.1, 0.62), [(0.0, ink(192, 132, 252, 0.18)), (0.74, none), (1.0, none)]),
            ];
            ([ink(13, 148, 136, 0.11), ink(22, 163, 74, 0.09), ink(124, 58, 237, 0.11)], glows)
        };
        let [teal, green, violet] = fan;
        let fan = Stops([(0.0, none), (turn(42.0), teal), (turn(88.0), green), (turn(138.0), violet), (turn(195.0), none)]);
        Self { size, fan, glows }
    }

    pub fn at(&self, x: f32, y: f32) -> Ink {
        let (across, down) = (x / self.size.0, y / self.size.1);
        // Clockwise from the top, and the fan opens at 200 degrees.
        let angle = (x - 0.52 * self.size.0).atan2(-0.08 * self.size.1 - y) - 200_f32.to_radians();
        let fan = self.fan.at(angle.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU);
        let below = self.glows.iter().rev().fold(Ink::default(), |below, glow| glow.at(across, down).over(below));
        fan.over(below)
    }
}

/// The light on the screen of the Reactor theme: scan lines, a glow from above and one along the edges.
pub struct Screen {
    light: Ink,
    size: (f32, f32),
    scale: f32,
}

impl Screen {
    pub fn new(light: Color, size: (f32, f32), scale: f32) -> Self {
        Self { light: Ink::of(light), size, scale }
    }

    pub fn at(&self, x: f32, y: f32) -> Ink {
        let (width, height) = self.size;
        let lit = |inside: f32| falloff(inside / self.scale / 9.0);
        let edge = 1.0 - lit(x) * lit(width - x) * lit(y) * lit(height - y);
        // The lines start inside the border.
        let line = if (y / self.scale - 1.0).rem_euclid(4.0) < 1.0 { 0.04 } else { 0.0 };
        // An ellipse that reaches the farthest corner.
        let away = ((x / width - 0.5) * 2.0).hypot(y / height) / std::f32::consts::SQRT_2;
        let above = 0.14 * (1.0 - away / 0.72).max(0.0);
        [edge * 0.1, line, above].iter().rev().fold(Ink::default(), |below, weight| self.light.faded(*weight).over(below))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lights_stand_where_the_stylesheet_puts_them() {
        let curtain = Curtain::new(Color::from_rgb_u8(0, 0, 0), true, (100.0, 100.0));
        let channels = |x, y| curtain.at(x, y).0;
        let (left, right, middle) = (channels(5.0, 8.0), channels(95.0, 8.0), channels(50.0, 72.0));
        assert!(left[1] > left[2], "green on the left");
        assert!(right[0] > right[1] && right[2] > right[1], "violet on the right");
        assert!(middle[3] < left[3] && middle[3] < right[3], "dark in between");
    }

    #[test]
    fn a_screen_is_brightest_at_the_top_and_on_its_lines() {
        let screen = Screen::new(Color::from_rgb_u8(255, 255, 255), (340.0, 700.0), 1.0);
        let light = |x, y| screen.at(x, y).0[3];
        assert!(light(170.0, 101.5) > light(170.0, 102.5), "a line and the row below it");
        assert!(light(170.0, 102.5) > light(170.0, 502.5), "above and below");
        assert!(light(1.5, 502.5) > light(170.0, 502.5), "edge and middle");
    }
}
