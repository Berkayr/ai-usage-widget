//! The color scheme chosen in the desktop settings.

use std::time::Duration;

use quotacore::session_bus::{Call, Session, put_text};

/// Whether the desktop asks for a dark appearance; none when it cannot be asked.
pub fn prefers_dark() -> Option<bool> {
    let mut body = Vec::new();
    put_text(&mut body, "org.freedesktop.appearance");
    put_text(&mut body, "color-scheme");
    let call = Call {
        destination: "org.freedesktop.portal.Desktop",
        path: "/org/freedesktop/portal/desktop",
        interface: "org.freedesktop.portal.Settings",
        member: "Read",
        signature: "ss",
        body,
    };
    let reply = Session::connect(Duration::from_millis(500)).ok()?.call(&call).ok()??;
    // A number inside two variants, so its four bytes come last. 1 is dark, 2 light, 0 no preference.
    let value = reply.last_chunk::<4>().filter(|_| reply.contains(&b'u'))?;
    Some(u32::from_le_bytes(*value) == 1)
}
