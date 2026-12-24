//! Draws the tray icon: the percentage as digits, or as a ring.

const GREY: [u8; 3] = [155, 159, 166];
const AMBER: [u8; 3] = [248, 193, 103];
const RED: [u8; 3] = [255, 132, 133];
const NEUTRAL: [u8; 3] = [238, 241, 245];
const TRACK: [u8; 3] = [88, 95, 105];
const BACKGROUND: [u8; 3] = [39, 43, 49];

/// Three bits in each of five rows; the last one is a question mark.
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

/// `size` × `size` pixels as alpha, red, green, blue.
pub fn argb(size: u32, percent: Option<f64>, is_ring: bool) -> Vec<u8> {
    let color = match percent {
        None => GREY,
        Some(80.0..) => RED,
        Some(50.0..) => AMBER,
        Some(_) => NEUTRAL,
    };
    let digits = if is_ring && percent.is_some() { Vec::new() } else { digits(percent) };
    let pixel = |x: u32, y: u32| {
        if is_ink(&digits, size, x, y) {
            return [255, color[0], color[1], color[2]];
        }
        let center = f64::from(size) / 2.0;
        let (dx, dy) = (f64::from(x) + 0.5 - center, f64::from(y) + 0.5 - center);
        let distance = if is_ring { dx.hypot(dy) } else { dx.abs().max(dy.abs()) };
        let alpha = ((center - distance).clamp(0.0, 1.0) * 255.0) as u8;
        let turn = (dy.atan2(dx) / std::f64::consts::TAU + 0.25).rem_euclid(1.0);
        let [red, green, blue] = match percent {
            Some(percent) if is_ring && distance > center * 0.66 => {
                if turn < percent / 100.0 {
                    color
                } else {
                    TRACK
                }
            }
            _ => BACKGROUND,
        };
        [alpha, red, green, blue]
    };
    (0..size).flat_map(|y| (0..size).flat_map(move |x| pixel(x, y))).collect()
}

fn digits(percent: Option<f64>) -> Vec<usize> {
    let Some(percent) = percent else { return vec![10] };
    (percent.round() as u32).to_string().bytes().map(|digit| usize::from(digit - b'0')).collect()
}

fn is_ink(digits: &[usize], size: u32, x: u32, y: u32) -> bool {
    let scale = (size / 16).max(1);
    let width = (4 * digits.len() as u32).saturating_sub(1) * scale;
    let (Some(x), Some(y)) = (x.checked_sub((size - width) / 2), y.checked_sub((size - 5 * scale) / 2)) else {
        return false;
    };
    let (column, row) = (x / scale, (y / scale) as usize);
    let glyph = digits.get((column / 4) as usize);
    column % 4 < 3 && glyph.and_then(|glyph| GLYPHS[*glyph].get(row)).is_some_and(|bits| bits & (4 >> (column % 4)) != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_and_ring_use_the_color_of_the_level() {
        let count = |pixels: &[u8], color: [u8; 3]| pixels.chunks(4).filter(|pixel| pixel[1..] == color).count();
        // A one has 8 pixels of ink and a zero 12.
        assert_eq!(count(&argb(16, Some(10.0), false), NEUTRAL), 20);
        assert_eq!(count(&argb(32, Some(80.0), false), RED), 4 * (13 + 12));
        assert!(count(&argb(16, None, true), GREY) > 0);
        let half = argb(32, Some(50.0), true);
        assert!(count(&half, AMBER).abs_diff(count(&half, TRACK)) < 40);
    }
}
