//! What the desktop settings say about colors.

use std::process::Command;
use std::time::Duration;

use quotacore::session_bus::{Call, Session, put_text};
use slint::Color;

/// Answers of the desktop portal; none when it cannot be asked or has no preference.
#[derive(Clone, Copy, Default)]
pub struct Desktop {
    pub is_dark: Option<bool>,
    pub accent: Option<Color>,
}

/// Opens the browser without waiting for it.
pub fn open_page(url: String) {
    std::thread::spawn(move || {
        if let Err(error) = Command::new("xdg-open").arg(url).status() {
            eprintln!("ai-usage-native: the browser did not open: {error}");
        }
    });
}

pub fn ask() -> Desktop {
    let Ok(mut session) = Session::connect(Duration::from_millis(500)) else { return Desktop::default() };
    let mut read = |key: &str| {
        let mut body = Vec::new();
        put_text(&mut body, "org.freedesktop.appearance");
        put_text(&mut body, key);
        let call = Call {
            destination: "org.freedesktop.portal.Desktop",
            path: "/org/freedesktop/portal/desktop",
            interface: "org.freedesktop.portal.Settings",
            member: "Read",
            signature: "ss",
            body,
        };
        session.call(&call).ok()?
    };
    Desktop {
        is_dark: read("color-scheme").and_then(|reply| color_scheme(&reply)),
        accent: read("accent-color").and_then(|reply| accent_color(&reply)),
    }
}

/// A number inside two variants, so its four bytes come last. 1 is dark, 2 light, 0 no preference.
fn color_scheme(reply: &[u8]) -> Option<bool> {
    let value = reply.last_chunk::<4>().filter(|_| reply.contains(&b'u'))?;
    Some(u32::from_le_bytes(*value) == 1)
}

/// Three numbers from 0 to 1 at the end; anything outside means that no color is set.
fn accent_color(reply: &[u8]) -> Option<Color> {
    let (channels, _) = reply.last_chunk::<24>().filter(|_| reply.windows(5).any(|part| part == b"(ddd)"))?.as_chunks::<8>();
    let channels: Vec<f64> = channels.iter().map(|channel| f64::from_le_bytes(*channel)).collect();
    let is_set = channels.iter().all(|channel| (0.0..=1.0).contains(channel));
    is_set.then(|| Color::from_rgb_f32(channels[0] as f32, channels[1] as f32, channels[2] as f32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_answers_of_the_portal() {
        assert_eq!(color_scheme(b"\x01v\0\x01u\0\0\0\x01\0\0\0"), Some(true));
        assert_eq!(color_scheme(b""), None);
        let reply = |red: f64| [b"\x01v\0\x05(ddd)\0".to_vec(), [red, 0.0, 1.0].map(f64::to_le_bytes).concat()].concat();
        assert_eq!(accent_color(&reply(1.0)), Some(Color::from_rgb_u8(255, 0, 255)));
        assert_eq!(accent_color(&reply(-1.0)), None);
    }
}
