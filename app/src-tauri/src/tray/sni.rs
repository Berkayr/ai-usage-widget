use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use gtk::{
    gio,
    glib::{
        self,
        translate::{from_glib_full, ToGlibPtr},
        variant::{ObjectPath, ToVariant},
        Variant,
    },
};

use super::*;

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_IFACE: &str = "com.canonical.dbusmenu";
const MENU_PATH: &str = "/Menu";

const INTERFACES: &str = r#"<node>
  <interface name="org.kde.StatusNotifierItem">
    <property name="Category" type="s" access="read"/>
    <property name="Id" type="s" access="read"/>
    <property name="Title" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="WindowId" type="i" access="read"/>
    <property name="IconName" type="s" access="read"/>
    <property name="IconPixmap" type="a(iiay)" access="read"/>
    <property name="ToolTip" type="(sa(iiay)ss)" access="read"/>
    <property name="ItemIsMenu" type="b" access="read"/>
    <property name="Menu" type="o" access="read"/>
    <method name="Activate"><arg type="i" direction="in"/><arg type="i" direction="in"/></method>
    <method name="SecondaryActivate"><arg type="i" direction="in"/><arg type="i" direction="in"/></method>
    <method name="ContextMenu"><arg type="i" direction="in"/><arg type="i" direction="in"/></method>
    <method name="Scroll"><arg type="i" direction="in"/><arg type="s" direction="in"/></method>
    <signal name="NewIcon"/>
    <signal name="NewToolTip"/>
  </interface>
  <interface name="com.canonical.dbusmenu">
    <property name="Version" type="u" access="read"/>
    <property name="TextDirection" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="IconThemePath" type="as" access="read"/>
    <method name="GetLayout"><arg type="i" direction="in"/><arg type="i" direction="in"/><arg type="as" direction="in"/><arg type="u" direction="out"/><arg type="(ia{sv}av)" direction="out"/></method>
    <method name="GetGroupProperties"><arg type="ai" direction="in"/><arg type="as" direction="in"/><arg type="a(ia{sv})" direction="out"/></method>
    <method name="GetProperty"><arg type="i" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="out"/></method>
    <method name="Event"><arg type="i" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="in"/><arg type="u" direction="in"/></method>
    <method name="EventGroup"><arg type="a(isvu)" direction="in"/><arg type="ai" direction="out"/></method>
    <method name="AboutToShow"><arg type="i" direction="in"/><arg type="b" direction="out"/></method>
    <method name="AboutToShowGroup"><arg type="ai" direction="in"/><arg type="ai" direction="out"/><arg type="ai" direction="out"/></method>
  </interface>
</node>"#;

struct Export {
    bus: gio::DBusConnection,
    presentation: Arc<Mutex<Presentation>>,
    watcher: String,
    registered: bool,
}

impl Drop for Export {
    fn drop(&mut self) {
        // Closing the private bus name makes the host remove the item immediately.
        self.bus.close(None::<&gio::Cancellable>, |_| {});
    }
}

#[derive(Default)]
struct WatcherState {
    owner: Option<String>,
    generation: u64,
    probing: bool,
    connecting: bool,
}

thread_local! {
    static EXPORT: RefCell<Option<Export>> = const { RefCell::new(None) };
    static WATCHER_STATE: RefCell<WatcherState> = RefCell::default();
}

fn schedule_probe<T: 'static>(
    context: &glib::MainContext,
    probe: impl std::future::Future<Output = T> + 'static,
    completed: impl FnOnce(T) + 'static,
) {
    context.spawn_local(async move { completed(probe.await) });
}

fn watcher_missing(error: &glib::Error) -> bool {
    let remote: Option<glib::GString> = unsafe {
        // GIO returns an owned string, or null for a local transport error.
        from_glib_full(gio::ffi::g_dbus_error_get_remote_error(error.to_glib_none().0))
    };
    matches!(remote.as_ref().map(|name| name.as_str()),
        Some("org.freedesktop.DBus.Error.NameHasNoOwner" | "org.freedesktop.DBus.Error.ServiceUnknown"))
}

async fn watcher() -> Option<Option<String>> {
    let bus = gio::bus_get_future(gio::BusType::Session).await.ok()?;
    let owner = match bus
        .call_future(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetNameOwner",
            Some(&(WATCHER,).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            200,
        )
        .await
    {
        Ok(value) => value.get::<(String,)>()?.0,
        Err(error) if watcher_missing(&error) => return Some(None),
        Err(_) => return None,
    };
    match bus
        .call_future(
            Some(&owner),
            "/StatusNotifierWatcher",
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(&(WATCHER, "IsStatusNotifierHostRegistered").to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            200,
        )
        .await
    {
        Ok(value) => Some(value.get::<(Variant,)>()?.0.get::<bool>()?.then_some(owner)),
        Err(error) if watcher_missing(&error) => Some(None),
        // A slow host has not confirmed that it went away.
        Err(_) => None,
    }
}

pub(super) fn poll_watcher(app: &tauri::AppHandle) {
    let Some(token) = WATCHER_STATE.with_borrow_mut(|state| {
        if state.probing { return None; }
        state.probing = true;
        Some(state.generation)
    }) else { return; };
    let handle = app.clone();
    schedule_probe(&glib::MainContext::default(), watcher(), move |observation| {
        let changed = WATCHER_STATE.with_borrow_mut(|state| {
            if state.generation != token { return false; }
            state.probing = false;
            let Some(owner) = observation else { return false; };
            if owner.is_none() { unavailable("no StatusNotifier host"); }
            if state.owner == owner { return false; }
            state.owner = owner;
            state.connecting = false;
            state.generation = state.generation.wrapping_add(1);
            true
        });
        if changed { super::reconcile(&handle); }
    });
}

async fn connect_private_bus() -> Result<gio::DBusConnection, glib::Error> {
    let address = gio::spawn_blocking(|| {
        gio::dbus_address_get_for_bus_sync(gio::BusType::Session, None::<&gio::Cancellable>)
    }).await.map_err(|_| glib::Error::new(gio::IOErrorEnum::Failed, "Session bus address unavailable"))??;
    let flags = gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
        | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION;
    gio::DBusConnection::for_address_future(&address, flags, None).await
}

fn start_export(app: &tauri::AppHandle, owner: String) {
    let Some(token) = WATCHER_STATE.with_borrow_mut(|state| {
        if state.connecting { return None; }
        state.connecting = true;
        Some(state.generation)
    }) else { return; };
    let handle = app.clone();
    schedule_probe(&glib::MainContext::default(), connect_private_bus(), move |bus| {
        let current = WATCHER_STATE.with_borrow_mut(|state| {
            if state.generation != token { return false; }
            state.connecting = false;
            true
        });
        if !current { return; }
        let export = bus.and_then(|bus| STATE.with_borrow(|state| {
            let display = state.display.as_ref().expect("display exists for the current watcher");
            Export::create(&handle, display, owner, bus)
        }));
        match export {
            Ok(export) => EXPORT.with_borrow_mut(|current| *current = Some(export)),
            Err(error) => unavailable(&error.to_string()),
        }
    });
}

pub(super) fn reconcile(app: &tauri::AppHandle, display: Option<&Display>, changed: bool) -> bool {
    let owner = WATCHER_STATE.with_borrow_mut(|state| {
        if display.is_none() {
            *state = WatcherState { generation: state.generation.wrapping_add(1), ..Default::default() };
        }
        state.owner.clone()
    });
    EXPORT.with_borrow_mut(|current| {
        if current.as_ref().map(|export| &export.watcher) != owner.as_ref() {
            *current = None;
        }
        let (Some(display), Some(owner)) = (display, owner) else {
            return false;
        };
        if let Some(export) = current {
            if changed { export.update(display); }
            return export.registered;
        }
        start_export(app, owner);
        false
    })
}

type Pixmaps = Vec<(i32, i32, Vec<u8>)>;

struct Presentation {
    pixmaps: Pixmaps,
    tooltip: String,
}

impl Presentation {
    fn new(display: &Display) -> Self {
        let pixmaps = [16, 32]
            .into_iter()
            .map(|size| {
                let mut bytes = model::icon(size, display.percent, display.style);
                // StatusNotifierItem pixmaps carry ARGB in network byte order.
                for pixel in bytes.chunks_exact_mut(4) {
                    pixel.rotate_right(1);
                }
                (size as i32, size as i32, bytes)
            })
            .collect();
        Self {
            pixmaps,
            tooltip: glib::markup_escape_text(&display.tooltip).to_string(),
        }
    }

    fn property(&self, name: &str) -> Variant {
        match name {
            "Category" => "ApplicationStatus".to_variant(),
            "Id" => "ai-usage".to_variant(),
            "Title" => "AI Usage".to_variant(),
            "Status" => "Active".to_variant(),
            "WindowId" => 0i32.to_variant(),
            "ItemIsMenu" => false.to_variant(),
            "Menu" => ObjectPath::try_from(MENU_PATH).unwrap().to_variant(),
            "IconPixmap" => self.pixmaps.to_variant(),
            "ToolTip" => ("", Pixmaps::new(), "AI Usage", &self.tooltip).to_variant(),
            _ => "".to_variant(),
        }
    }
}

impl Export {
    fn create(
        app: &tauri::AppHandle,
        display: &Display,
        watcher: String,
        bus: gio::DBusConnection,
    ) -> Result<Self, glib::Error> {
        bus.set_exit_on_close(false);
        let export = Self {
            bus,
            presentation: Arc::new(Mutex::new(Presentation::new(display))),
            watcher,
            registered: false,
        };
        export.register_objects(app)?;
        export.register_with_watcher(app);
        Ok(export)
    }

    fn register_objects(&self, app: &tauri::AppHandle) -> Result<(), glib::Error> {
        let info = gio::DBusNodeInfo::for_xml(INTERFACES)?;
        let presentation = self.presentation.clone();
        let handle = app.clone();
        self.bus
            .register_object(ITEM_PATH, &info.lookup_interface(ITEM).unwrap())
            .method_call(move |_, _, _, _, method, args, reply| {
                reply.return_value(None);
                if matches!(method, "Activate" | "SecondaryActivate") {
                    let point = args.get::<(i32, i32)>().filter(|point| *point != (0, 0));
                    action(&handle, Action::Toggle, point);
                }
            })
            .property(move |_, _, _, _, name| {
                presentation
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .property(name)
            })
            .set_property(|_, _, _, _, _, _| false)
            .build()?;
        let handle = app.clone();
        self.bus
            .register_object(MENU_PATH, &info.lookup_interface(MENU_IFACE).unwrap())
            .method_call(move |_, _, _, _, method, args, reply| menu_call(&handle, method, args, reply))
            .property(|_, _, _, _, name| match name {
                "Version" => 3u32.to_variant(),
                "TextDirection" => "ltr".to_variant(),
                "IconThemePath" => Vec::<String>::new().to_variant(),
                _ => "normal".to_variant(),
            })
            .set_property(|_, _, _, _, _, _| false)
            .build()?;
        Ok(())
    }

    fn register_with_watcher(&self, app: &tauri::AppHandle) {
        let handle = app.clone();
        let name = self
            .bus
            .unique_name()
            .expect("private session bus has a unique name");
        self.bus.call(
            Some(&self.watcher),
            "/StatusNotifierWatcher",
            WATCHER,
            "RegisterStatusNotifierItem",
            Some(&(ITEM_PATH,).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            2000,
            None::<&gio::Cancellable>,
            move |result| {
                let ready = EXPORT.with_borrow_mut(|current| {
                    let Some(export) = current
                        .as_mut()
                        .filter(|export| export.bus.unique_name().as_ref() == Some(&name))
                    else {
                        return false;
                    };
                    match result {
                        Ok(_) => {
                            export.registered = true;
                            true
                        }
                        Err(error) => {
                            unavailable(&error.to_string());
                            *current = None;
                            false
                        }
                    }
                });
                if ready {
                    STATE.with_borrow_mut(|state| state.available = true);
                    sync_widget(&handle);
                }
            },
        );
    }

    fn update(&self, display: &Display) {
        *self.presentation.lock().unwrap_or_else(|e| e.into_inner()) = Presentation::new(display);
        for signal in ["NewIcon", "NewToolTip"] {
            if let Err(error) = self.bus.emit_signal(None, ITEM_PATH, ITEM, signal, None) {
                unavailable(&error.to_string());
            }
        }
    }
}

type Properties = BTreeMap<String, Variant>;
type MenuEvent = (i32, String, Variant, u32);

fn menu_properties(id: i32, requested: &[String]) -> Option<Properties> {
    let mut props = Properties::new();
    if id == 0 {
        props.insert("children-display".into(), "submenu".to_variant());
    } else {
        let (label, _) = MENU.get(usize::try_from(id.checked_sub(1)?).ok()?)?;
        props.insert("label".into(), label.to_variant());
        props.insert("enabled".into(), true.to_variant());
        props.insert("visible".into(), true.to_variant());
    }
    if !requested.is_empty() {
        props.retain(|name, _| requested.contains(name));
    }
    Some(props)
}

fn menu_reply(method: &str, args: &Variant) -> Option<Variant> {
    match method {
        "GetLayout" => {
            let (id, depth, keys) = args.get::<(i32, i32, Vec<String>)>()?;
            let props = menu_properties(id, &keys)?;
            let children: Vec<_> = (1..=MENU.len() as i32)
                .filter(|_| id == 0 && depth != 0)
                .filter_map(|id| {
                    Some((id, menu_properties(id, &keys)?, Vec::<Variant>::new()).to_variant())
                })
                .collect();
            Some((1u32, (id, props, children)).to_variant())
        }
        "GetGroupProperties" => {
            let (ids, keys) = args.get::<(Vec<i32>, Vec<String>)>()?;
            let rows: Vec<_> = ids
                .into_iter()
                .filter_map(|id| Some((id, menu_properties(id, &keys)?)))
                .collect();
            Some((rows,).to_variant())
        }
        "GetProperty" => {
            let (id, key) = args.get::<(i32, String)>()?;
            Some((menu_properties(id, &[])?.remove(&key)?,).to_variant())
        }
        "AboutToShow" => Some((false,).to_variant()),
        "AboutToShowGroup" => Some((Vec::<i32>::new(), Vec::<i32>::new()).to_variant()),
        _ => None,
    }
}

fn menu_call(
    app: &tauri::AppHandle,
    method: &str,
    args: Variant,
    reply: gio::DBusMethodInvocation,
) {
    let events = match method {
        "Event" => args.get::<MenuEvent>().map(|event| vec![event]),
        "EventGroup" => args.get::<(Vec<MenuEvent>,)>().map(|(events,)| events),
        _ => {
            if let Some(value) = menu_reply(method, &args) {
                reply.return_value(Some(&value));
            } else {
                reply.return_dbus_error(
                    "com.canonical.dbusmenu.Error",
                    "Unknown menu item or method",
                );
            }
            return;
        }
    };
    let failed = (Vec::<i32>::new(),).to_variant();
    reply.return_value((method == "EventGroup").then_some(&failed));
    for (id, event, _, _) in events.into_iter().flatten() {
        if event != "clicked" {
            continue;
        }
        if let Some((_, command)) = id.checked_sub(1).and_then(|i| MENU.get(i as usize)) {
            action(app, *command, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_watcher_probe_yields_to_the_main_context() {
        let context = glib::MainContext::new();
        let completed = std::rc::Rc::new(std::cell::Cell::new(false));
        let result = completed.clone();
        let timer = glib::timeout_future(Duration::from_millis(50));
        schedule_probe(&context, timer, move |()| result.set(true));
        assert!(!completed.get(), "watcher polling blocked until the probe completed");
        while !completed.get() {
            context.iteration(true);
        }
    }

    #[test]
    fn menu_layout_encodes_dbusmenu_rows() {
        let args = (0i32, -1i32, Vec::<String>::new()).to_variant();
        let layout = menu_reply("GetLayout", &args).unwrap();
        assert_eq!(layout.type_().as_str(), "(u(ia{sv}av))");
        let (_, (_, _, children)) = layout
            .get::<(u32, (i32, Properties, Vec<Variant>))>()
            .unwrap();
        assert_eq!(children.len(), MENU.len());
        assert_eq!(
            menu_properties(2, &[]).unwrap()["label"]
                .get::<String>()
                .unwrap(),
            "Refresh"
        );
        assert!(menu_properties(i32::MIN, &[]).is_none());
    }
}
