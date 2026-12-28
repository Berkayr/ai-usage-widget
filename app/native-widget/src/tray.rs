//! The tray icon and its menu, as a StatusNotifierItem with a dbusmenu on the session bus.

use std::io;
use std::os::fd::{AsFd, BorrowedFd};
use std::time::Duration;

use quotacore::session_bus::{Arguments, Call, Kind, Message, Session, align, put_array, put_signature, put_text, put_u32};

use crate::readout::Readout;
use crate::tray_icon;

const BUS: &str = "org.freedesktop.DBus";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";
const MENU_PATH: &str = "/Menu";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    OpenPopup,
    /// The icon was clicked, at this place on the screen if the panel tells.
    TogglePopup(Option<(i32, i32)>),
    Refresh,
    OpenSettings,
    ToggleWidget,
    Quit,
}

/// Menu items are numbered from 1.
const ITEMS: [(&str, Action); 5] = [
    ("Open popup", Action::OpenPopup),
    ("Refresh", Action::Refresh),
    ("Settings", Action::OpenSettings),
    ("Show/Hide widget", Action::ToggleWidget),
    ("Quit", Action::Quit),
];

/// Calls whose answer decides whether the icon is on screen.
#[derive(Default)]
struct Pending {
    host: Option<u32>,
    registration: Option<u32>,
}

pub struct Tray {
    session: Session,
    pending: Pending,
    readout: Readout,
    /// A panel shows the icon.
    pub is_shown: bool,
}

impl Tray {
    pub fn new(readout: Readout) -> io::Result<Self> {
        let session = Session::connect(Duration::from_millis(500))?;
        let mut tray = Self { session, pending: Pending::default(), readout, is_shown: false };
        // The panel can start later than this program, or start again.
        let owner = format!("type='signal',sender='{BUS}',member='NameOwnerChanged',arg0='{WATCHER}'");
        for rule in [owner, format!("type='signal',interface='{WATCHER}'")] {
            let mut body = Vec::new();
            put_text(&mut body, &rule);
            let path = "/org/freedesktop/DBus";
            tray.session.start_call(&Call {
                destination: BUS,
                path,
                interface: BUS,
                member: "AddMatch",
                signature: "s",
                body,
            })?;
        }
        tray.ask_host()?;
        Ok(tray)
    }

    pub fn update(&mut self, readout: Readout) -> io::Result<()> {
        if self.readout == readout {
            return Ok(());
        }
        self.readout = readout;
        self.session.signal(ITEM_PATH, ITEM, "NewIcon")?;
        self.session.signal(ITEM_PATH, ITEM, "NewToolTip")
    }

    /// Answers what has arrived; call it when the connection is readable.
    pub fn handle(&mut self) -> io::Result<Vec<Action>> {
        let mut actions = Vec::new();
        loop {
            let message = self.session.receive()?;
            match message.kind {
                Kind::Call => actions.extend(self.answer(&message)?),
                Kind::Signal => self.follow_watcher(&message)?,
                Kind::Reply | Kind::Refusal => self.follow_registration(&message)?,
            }
            if !self.session.has_buffered() {
                return Ok(actions);
            }
        }
    }

    fn ask_host(&mut self) -> io::Result<()> {
        let mut body = Vec::new();
        put_text(&mut body, WATCHER);
        put_text(&mut body, "IsStatusNotifierHostRegistered");
        let call = Call { destination: WATCHER, path: WATCHER_PATH, interface: PROPERTIES, member: "Get", signature: "ss", body };
        self.pending.host = Some(self.session.start_call(&call)?);
        Ok(())
    }

    fn follow_watcher(&mut self, signal: &Message) -> io::Result<()> {
        match signal.member.as_str() {
            "NameOwnerChanged" => {
                self.is_shown = false;
                // An answer of the earlier panel says nothing about this one.
                self.pending.registration = None;
                self.ask_host()
            }
            "StatusNotifierHostRegistered" | "StatusNotifierHostUnregistered" => self.ask_host(),
            _ => Ok(()),
        }
    }

    fn follow_registration(&mut self, reply: &Message) -> io::Result<()> {
        if reply.reply_to == self.pending.host {
            self.pending.host = None;
            let mut arguments = Arguments::new(&reply.body);
            let has_host = reply.kind == Kind::Reply && arguments.signature() == Some("b") && arguments.u32() == Some(1);
            if !has_host {
                self.is_shown = false;
            } else if !self.is_shown {
                let mut body = Vec::new();
                put_text(&mut body, ITEM_PATH);
                let member = "RegisterStatusNotifierItem";
                let call = Call { destination: WATCHER, path: WATCHER_PATH, interface: WATCHER, member, signature: "s", body };
                self.pending.registration = Some(self.session.start_call(&call)?);
            }
        } else if reply.reply_to == self.pending.registration {
            self.pending.registration = None;
            self.is_shown = reply.kind == Kind::Reply;
        }
        Ok(())
    }

    fn answer(&mut self, call: &Message) -> io::Result<Option<Action>> {
        let mut arguments = Arguments::new(&call.body);
        let known: &[&str] = match call.path.as_str() {
            ITEM_PATH => &ITEM_PROPERTIES,
            MENU_PATH => &MENU_PROPERTIES,
            _ => {
                self.session.refuse(call, "org.freedesktop.DBus.Error.UnknownObject")?;
                return Ok(None);
            }
        };
        match (call.interface.as_str(), call.member.as_str()) {
            (PROPERTIES, "GetAll") => {
                let mut body = Vec::new();
                put_array(&mut body, 8, |bytes| {
                    for name in known {
                        align(bytes, 8);
                        put_text(bytes, name);
                        self.put_property(bytes, name);
                    }
                });
                self.session.reply(call, "a{sv}", &body)?;
            }
            (PROPERTIES, "Get") => {
                let name = arguments.text().and_then(|_| arguments.text()).unwrap_or_default();
                if !known.contains(&name) {
                    self.session.refuse(call, "org.freedesktop.DBus.Error.UnknownProperty")?;
                    return Ok(None);
                }
                let mut body = Vec::new();
                self.put_property(&mut body, name);
                self.session.reply(call, "v", &body)?;
            }
            (ITEM, "Activate" | "SecondaryActivate") => {
                let at = arguments.i32().zip(arguments.i32()).filter(|at| *at != (0, 0));
                self.session.reply(call, "", &[])?;
                return Ok(Some(Action::TogglePopup(at)));
            }
            // The panel shows the menu.
            (ITEM, "ContextMenu" | "Scroll") => self.session.reply(call, "", &[])?,
            (MENU, "Event") => {
                let (id, event) = (arguments.i32(), arguments.text());
                self.session.reply(call, "", &[])?;
                return Ok(id.and_then(item).filter(|_| event == Some("clicked")).map(|(_, action)| action));
            }
            // Without EventGroup, clients send single events.
            (MENU, member) => match menu_reply(member, &mut arguments) {
                Some((signature, body)) => self.session.reply(call, signature, &body)?,
                None => self.session.refuse(call, "org.freedesktop.DBus.Error.UnknownMethod")?,
            },
            _ => self.session.refuse(call, "org.freedesktop.DBus.Error.UnknownMethod")?,
        }
        Ok(None)
    }

    fn put_property(&self, bytes: &mut Vec<u8>, name: &str) {
        let mut text = |signature: &str, text: &str| {
            put_signature(bytes, signature);
            put_text(bytes, text);
        };
        match name {
            "Category" => text("s", "ApplicationStatus"),
            "Id" => text("s", "ai-usage"),
            "Title" => text("s", "AI Usage"),
            "Status" => text("s", if self.readout.tooltip.is_empty() { "Passive" } else { "Active" }),
            "Menu" => text("o", MENU_PATH),
            // The menu has properties of its own, with other names.
            "TextDirection" => text("s", "ltr"),
            "WindowId" | "ItemIsMenu" => {
                put_signature(bytes, if name == "WindowId" { "i" } else { "b" });
                put_u32(bytes, 0);
            }
            "Version" => {
                put_signature(bytes, "u");
                put_u32(bytes, 3);
            }
            "IconPixmap" => {
                put_signature(bytes, "a(iiay)");
                put_array(bytes, 8, |bytes| {
                    for size in [16, 32] {
                        align(bytes, 8);
                        put_u32(bytes, size);
                        put_u32(bytes, size);
                        let pixels = tray_icon::argb(size, self.readout.percent, self.readout.is_ring);
                        put_array(bytes, 1, |bytes| bytes.extend(pixels));
                    }
                });
            }
            "ToolTip" => {
                put_signature(bytes, "(sa(iiay)ss)");
                align(bytes, 8);
                put_text(bytes, "");
                put_array(bytes, 8, |_| {});
                put_text(bytes, "AI Usage");
                put_text(bytes, &escaped(&self.readout.tooltip));
            }
            _ => text("s", ""),
        }
    }
}

impl AsFd for Tray {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.session.as_fd()
    }
}

const ITEM_PROPERTIES: [&str; 10] =
    ["Category", "Id", "Title", "Status", "WindowId", "IconName", "IconPixmap", "ToolTip", "ItemIsMenu", "Menu"];
const MENU_PROPERTIES: [&str; 2] = ["Version", "TextDirection"];

/// Panels show tool tips as rich text.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn item(id: i32) -> Option<(&'static str, Action)> {
    ITEMS.get(usize::try_from(id).ok()?.checked_sub(1)?).copied()
}

/// The properties of a menu item as `a{sv}`; 0 is the menu itself. An empty `wanted` means all.
fn put_item(bytes: &mut Vec<u8>, id: i32, wanted: &[&str]) {
    let (key, text) = match item(id) {
        Some((label, _)) => ("label", label),
        None => ("children-display", "submenu"),
    };
    put_array(bytes, 8, |bytes| {
        if wanted.is_empty() || wanted.contains(&key) {
            align(bytes, 8);
            put_text(bytes, key);
            put_signature(bytes, "s");
            put_text(bytes, text);
        }
    });
}

fn menu_reply(member: &str, arguments: &mut Arguments) -> Option<(&'static str, Vec<u8>)> {
    let is_known = |id: &i32| *id == 0 || item(*id).is_some();
    let mut body = Vec::new();
    let signature = match member {
        "GetLayout" => {
            let id = arguments.i32().filter(is_known)?;
            let depth = arguments.i32()?;
            let wanted = arguments.array(Arguments::text)?;
            put_u32(&mut body, 1); // revision
            align(&mut body, 8);
            put_u32(&mut body, id.cast_unsigned());
            put_item(&mut body, id, &wanted);
            put_array(&mut body, 1, |bytes| {
                let children = if id == 0 && depth != 0 { ITEMS.len() } else { 0 };
                for child in 1..=children {
                    put_signature(bytes, "(ia{sv}av)");
                    align(bytes, 8);
                    put_u32(bytes, child as u32);
                    put_item(bytes, child as i32, &wanted);
                    put_array(bytes, 1, |_| {});
                }
            });
            "u(ia{sv}av)"
        }
        "GetGroupProperties" => {
            let ids = arguments.array(Arguments::i32)?;
            let wanted = arguments.array(Arguments::text)?;
            put_array(&mut body, 8, |bytes| {
                for id in ids.into_iter().filter(is_known) {
                    align(bytes, 8);
                    put_u32(bytes, id.cast_unsigned());
                    put_item(bytes, id, &wanted);
                }
            });
            "a(ia{sv})"
        }
        "AboutToShow" => {
            put_u32(&mut body, 0);
            "b"
        }
        _ => return None,
    };
    Some((signature, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_lists_its_items() {
        let mut request = Vec::new();
        for value in [0, u32::MAX, 0] {
            put_u32(&mut request, value);
        }
        let (signature, body) = menu_reply("GetLayout", &mut Arguments::new(&request)).unwrap();
        assert_eq!(signature, "u(ia{sv}av)");
        let text = String::from_utf8_lossy(&body);
        assert!(ITEMS.iter().all(|(label, _)| text.contains(label)));
        assert!(menu_reply("GetLayout", &mut Arguments::new(&[9; 12])).is_none());
        assert_eq!((item(0), item(-1), item(6)), (None, None, None));
    }
}
