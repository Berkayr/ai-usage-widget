//! Sends one desktop notification over the session bus.
use std::io;
use std::time::Duration;

use crate::session_bus::{Call, Session, align, put_text, put_u32};

const SERVICE: &str = "org.freedesktop.Notifications";

fn call(title: &str, body: &str) -> io::Result<bool> {
    let mut session = Session::connect(Duration::from_secs(4))?;
    let mut arguments = Vec::new();
    put_text(&mut arguments, "AI Usage");
    put_u32(&mut arguments, 0);
    for text in ["ai-usage", title, body] {
        put_text(&mut arguments, text);
    }
    put_u32(&mut arguments, 0); // no actions
    put_u32(&mut arguments, 0); // no hints; dictionary entries start on 8 bytes even when absent
    align(&mut arguments, 8);
    put_u32(&mut arguments, 5000);
    let path = "/org/freedesktop/Notifications";
    let notify =
        Call { destination: SERVICE, path, interface: SERVICE, member: "Notify", signature: "susssasa{sv}i", body: arguments };
    Ok(session.call(&notify)?.is_some())
}

/// Show a notification; false when no notification service accepted it.
pub fn show(title: &str, body: &str) -> bool {
    let escape = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\0', "");
    call(&escape(title), &escape(body)).unwrap_or(false)
}
