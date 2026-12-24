//! A Slint platform for one Wayland layer surface: shared memory, no GPU, one event loop.

use std::cell::{Cell, RefCell};
use std::error::Error;
use std::mem::MaybeUninit;
use std::num::NonZeroU32;
use std::os::fd::AsFd;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use quotacore::json::Object;
use quotacore::paths::{data_path, desktop_settings_path, home_dir, read_object};
use quotacore::time::Stamp;
use quotacore::value::plain_number;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::inotify;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter, update_timers_and_animations};
use slint::{ComponentHandle, Model, PlatformError};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::client::globals::{GlobalList, registry_queue_init};
use smithay_client_toolkit::reexports::client::protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_surface};
use smithay_client_toolkit::reexports::client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerHandler};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::shell::xdg::XdgShell;
use smithay_client_toolkit::shell::xdg::window::{Window, WindowConfigure, WindowDecorations, WindowHandler};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry, delegate_seat, delegate_shm,
    delegate_xdg_shell, delegate_xdg_window, registry_handlers,
};

use crate::blur::Blur;
use crate::canvas::{Canvas, Role};
use crate::desktop::{self, Desktop};
use crate::look::{Look, Surface};
use crate::popup_window::{self, PopupWindow, Wish};
use crate::readout::Readout;
use crate::settings_window::SettingsWindow;
use crate::tray::{Action, Tray};
use crate::{Theme, Widget, model, sizing};

/// The window Slint made last, for whoever creates a component.
pub type Newest = Rc<RefCell<Option<Rc<MinimalSoftwareWindow>>>>;

struct Backend {
    newest: Newest,
    started: Instant,
}

impl Platform for Backend {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        *self.newest.borrow_mut() = Some(window.clone());
        Ok(window)
    }
    fn duration_since_start(&self) -> Duration {
        self.started.elapsed()
    }
}

/// Shows a component and returns the window that it draws in.
pub fn show(component: &impl ComponentHandle, newest: &Newest) -> Result<Rc<MinimalSoftwareWindow>, PlatformError> {
    component.show()?;
    newest.take().ok_or(PlatformError::NoPlatform)
}

/// Reports when a file in a directory has been replaced.
struct Watch(rustix::fd::OwnedFd, &'static [u8]);

impl Watch {
    fn new(directory: &Path, name: &'static [u8]) -> std::io::Result<Self> {
        std::fs::create_dir_all(directory)?;
        let fd = inotify::init(inotify::CreateFlags::NONBLOCK | inotify::CreateFlags::CLOEXEC)?;
        inotify::add_watch(&fd, directory, inotify::WatchFlags::MOVED_TO | inotify::WatchFlags::CLOSE_WRITE)?;
        Ok(Self(fd, name))
    }

    fn take_change(&self) -> bool {
        let mut buffer = [MaybeUninit::uninit(); 4096];
        let mut reader = inotify::Reader::new(&self.0, &mut buffer);
        let mut is_changed = false;
        while let Ok(event) = reader.next() {
            is_changed |= event.file_name().is_some_and(|name| name.to_bytes() == self.1);
        }
        is_changed
    }
}

/// The settings that a surface cannot change once it exists.
#[derive(Clone, Default, PartialEq)]
struct Place {
    position: String,
    is_top: bool,
    margin: i32,
}

impl Place {
    fn of(settings: &Object) -> Self {
        let linux = settings.field("linux");
        Self {
            position: settings.text("position").unwrap_or("Top right").to_owned(),
            is_top: linux.text("layer") == Some("top"),
            margin: plain_number(linux.field("margin")).unwrap_or(12.0).clamp(0.0, 64.0) as i32,
        }
    }
}

pub struct State {
    registry: RegistryState,
    globals: GlobalList,
    handle: QueueHandle<State>,
    seats: SeatState,
    outputs: OutputState,
    shm: Shm,
    pool: SlotPool,
    shell: LayerShell,
    compositor: CompositorState,
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    snapshot: Object,
    settings: Object,
    place: Place,
    look: Surface,
    window: Rc<MinimalSoftwareWindow>,
    widget: Widget,
    /// None while the widget is hidden.
    canvas: Option<Canvas>,
    desktop: Desktop,
    tray: Option<Tray>,
    newest: Newest,
    popup: Option<PopupWindow>,
    popup_lost_focus: Option<Instant>,
    /// None on a desktop without application windows.
    windows: Option<XdgShell>,
    settings_window: Option<SettingsWindow>,
    wants_settings: Rc<Cell<bool>>,
    /// What the tray menu last asked for; the settings decide until then.
    hidden_by_menu: Option<bool>,
    is_closed: bool,
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init(&connection)?;
    let handle = queue.handle();
    let compositor = CompositorState::bind(&globals, &handle)?;
    let shell = LayerShell::bind(&globals, &handle).map_err(|_| "this desktop does not support layer-shell")?;
    let shm = Shm::bind(&globals, &handle)?;

    let newest = Newest::default();
    slint::platform::set_platform(Box::new(Backend { newest: newest.clone(), started: Instant::now() }))?;
    let widget = Widget::new()?;
    let window = show(&widget, &newest)?;
    let refreshing = Arc::new(AtomicBool::new(false));
    widget.on_refresh({
        let (widget, refreshing) = (widget.as_weak(), refreshing.clone());
        move || {
            if refreshing.swap(true, Ordering::AcqRel) {
                return;
            }
            if let Some(widget) = widget.upgrade() {
                widget.set_refreshing(true);
            }
            let refreshing = refreshing.clone();
            std::thread::spawn(move || {
                quotacore::cli::embed(&["write".into()], Vec::new());
                refreshing.store(false, Ordering::Release);
            });
        }
    });

    let wants_settings = Rc::new(Cell::new(false));
    widget.on_open_settings({
        let wants_settings = wants_settings.clone();
        move || wants_settings.set(true)
    });

    let mut state = State {
        registry: RegistryState::new(&globals),
        seats: SeatState::new(&globals, &handle),
        outputs: OutputState::new(&globals, &handle),
        pool: SlotPool::new(340 * 746 * 4, &shm)?,
        shm,
        shell,
        compositor,
        pointer: None,
        keyboard: None,
        snapshot: Object::new(),
        settings: Object::new(),
        place: Place::default(),
        look: Surface::default(),
        window,
        widget,
        canvas: None,
        desktop: Desktop::default(),
        tray: None,
        newest,
        popup: None,
        popup_lost_focus: None,
        windows: XdgShell::bind(&globals, &handle).ok(),
        settings_window: None,
        wants_settings,
        globals,
        handle,
        hidden_by_menu: None,
        is_closed: false,
    };
    let snapshot_watch = Watch::new(&home_dir(), b"snapshot.json")?;
    let settings_path = desktop_settings_path();
    let settings_watch = Watch::new(settings_path.parent().unwrap_or(Path::new("/")), b"settings.json")?;
    state.load();
    while !state.is_closed {
        update_timers_and_animations();
        state.place();
        state.fit();
        if let Some(canvas) = &state.canvas {
            canvas.draw(&mut state.pool, &state.compositor, &state.look)?;
        }
        if let Some(popup) = &mut state.popup {
            popup.draw(&mut state.pool, &state.compositor)?;
        }
        if let Some(window) = &state.settings_window {
            window.draw(&mut state.pool, &state.compositor)?;
        }
        queue.dispatch_pending(&mut state)?;
        queue.flush()?;
        // Events that arrived meanwhile must be handled before waiting.
        let Some(guard) = queue.prepare_read() else { continue };
        let is_busy = state.widget.get_refreshing();
        // Countdowns change with the minute; a running refresh is checked sooner.
        let wait = if is_busy { 0.2 } else { 60.0 - quotacore::time::epoch_now().rem_euclid(60.0) + 0.05 };
        let wait = Duration::from_secs_f64(wait);
        let wait = slint::platform::duration_until_next_timer_update().map_or(wait, |next| next.min(wait));
        let (is_readable, is_changed, is_called, is_idle) = {
            let fd = guard.connection_fd();
            let mut fds: Vec<PollFd> = [fd.as_fd(), snapshot_watch.0.as_fd(), settings_watch.0.as_fd()]
                .map(|fd| PollFd::from_borrowed_fd(fd, PollFlags::IN))
                .into();
            fds.extend(state.tray.as_ref().map(|tray| PollFd::new(tray, PollFlags::IN)));
            let timeout = Timespec { tv_sec: wait.as_secs() as i64, tv_nsec: i64::from(wait.subsec_nanos()) };
            let ready = match poll(&mut fds, Some(&timeout)) {
                Err(rustix::io::Errno::INTR) => 0,
                result => result?,
            };
            (
                !fds[0].revents().is_empty(),
                !fds[1].revents().is_empty() || !fds[2].revents().is_empty(),
                fds.get(3).is_some_and(|fd| !fd.revents().is_empty()),
                ready == 0,
            )
        };
        if is_readable {
            guard.read()?;
        } else {
            drop(guard);
        }
        queue.dispatch_pending(&mut state)?;
        if is_called {
            state.answer_tray();
        }
        state.answer_popup();
        state.answer_settings();
        let is_finished = is_busy && !refreshing.load(Ordering::Acquire);
        if is_finished {
            state.widget.set_refreshing(false);
        }
        // Both are read, so that neither stays ready.
        let is_changed = is_changed && (snapshot_watch.take_change() | settings_watch.take_change());
        if is_changed || is_finished || (is_idle && !is_busy) {
            state.load();
        }
    }
    Ok(())
}

impl State {
    fn load(&mut self) {
        // An unreadable file keeps what is on screen; a missing one is an empty one.
        let read = |path: &Path, last: &mut Object| match read_object(path) {
            Ok(object) => *last = object,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => *last = Object::new(),
            Err(error) => eprintln!("ai-usage-native: {}: {error}", path.display()),
        };
        read(&desktop_settings_path(), &mut self.settings);
        read(&data_path("snapshot.json"), &mut self.snapshot);
        self.desktop = desktop::ask();
        let now = Stamp::now();
        let look = Look::of(&self.settings, &self.desktop);
        look.apply(&self.widget.global::<Theme>());
        self.widget.set_cards(model::cards(&self.snapshot, &self.settings, &look, now));
        self.look = look.surface;
        self.widget.set_status(model::status(&self.snapshot));
        // The surface below the contents is not Slint's, which would see no change.
        self.window.request_redraw();
        self.update_tray(now);
        self.update_popup();
        self.update_settings_window();
    }

    fn update_tray(&mut self, now: Stamp) {
        if !self.settings.field("tray").field("enabled").is_true() {
            self.tray = None;
            self.hidden_by_menu = None;
            return;
        }
        let readout = Readout::of(&self.snapshot, &self.settings, now);
        let result = match &mut self.tray {
            Some(tray) => tray.update(readout),
            None => Tray::new(readout).map(|tray| self.tray = Some(tray)),
        };
        self.keep_tray(result);
    }

    fn answer_tray(&mut self) {
        let Some(tray) = &mut self.tray else { return };
        let actions = tray.handle();
        for action in actions.as_deref().unwrap_or_default() {
            match *action {
                Action::OpenPopup => self.open_popup(None),
                Action::TogglePopup(at) => self.toggle_popup(at),
                Action::Refresh => {
                    self.open_popup(None);
                    self.widget.invoke_refresh();
                }
                Action::OpenSettings => self.wants_settings.set(true),
                Action::ToggleWidget => self.hidden_by_menu = Some(!self.is_hidden()),
                Action::Quit => self.is_closed = true,
            }
        }
        self.keep_tray(actions);
    }

    /// Without a session bus there is no tray icon; the next minute tries again.
    fn keep_tray<T>(&mut self, result: std::io::Result<T>) {
        if let Err(error) = result {
            eprintln!("ai-usage-native: the tray icon is not available: {error}");
            self.tray = None;
        }
    }

    /// A click on the icon takes the focus from an open popup, which closes it before the click arrives here.
    fn toggle_popup(&mut self, at: Option<(i32, i32)>) {
        let was_open = self.popup_lost_focus.is_some_and(|time| time.elapsed() < Duration::from_millis(220));
        if self.popup.take().is_none() && !was_open {
            self.open_popup(at);
        }
    }

    fn open_popup(&mut self, at: Option<(i32, i32)>) {
        if self.popup.is_some() {
            return;
        }
        let outputs = self.outputs.outputs().filter_map(|output| Some((self.outputs.info(&output)?, output)));
        let spot = popup_window::spot(outputs.collect(), at);
        let surface = self.compositor.create_surface(&self.handle);
        let output = spot.output.as_ref();
        let layer = self.shell.create_layer_surface(&self.handle, surface, Layer::Top, Some("ai-usage-popup"), output);
        match PopupWindow::new(layer, &spot, &self.newest) {
            Ok(popup) => self.popup = Some(popup),
            Err(error) => eprintln!("ai-usage-native: the popup did not open: {error}"),
        }
        self.update_popup();
    }

    fn update_popup(&mut self) {
        // Without the icon there is nothing the popup belongs to.
        if !self.tray.as_ref().is_some_and(|tray| tray.is_shown) {
            self.popup = None;
        }
        if let Some(popup) = &mut self.popup {
            popup.update(&self.snapshot, &self.settings, &self.desktop);
        }
    }

    fn answer_popup(&mut self) {
        let Some(popup) = &self.popup else { return };
        popup.set_refreshing(self.widget.get_refreshing());
        for wish in popup.take_wishes() {
            match wish {
                Wish::Close => self.popup = None,
                Wish::Refresh => self.widget.invoke_refresh(),
                Wish::OpenSettings => {
                    self.wants_settings.set(true);
                    self.popup = None;
                }
                Wish::ShowWidget => {
                    self.hidden_by_menu = Some(false);
                    self.popup = None;
                }
                Wish::Select(provider) => {
                    if let Some(popup) = &mut self.popup {
                        popup.selected = provider;
                    }
                    self.update_popup();
                }
            }
        }
    }

    fn open_settings(&mut self) {
        let Some(shell) = self.windows.as_ref().filter(|_| self.settings_window.is_none()) else { return };
        let surface = self.compositor.create_surface(&self.handle);
        let window = shell.create_window(surface, WindowDecorations::RequestServer, &self.handle);
        match SettingsWindow::new(window, &self.settings, &self.newest) {
            Ok(window) => self.settings_window = Some(window),
            Err(error) => eprintln!("ai-usage-native: the settings did not open: {error}"),
        }
        self.update_settings_window();
    }

    fn update_settings_window(&mut self) {
        if let Some(window) = &mut self.settings_window {
            window.update(&self.snapshot, &self.settings, &self.desktop);
        }
    }

    fn answer_settings(&mut self) {
        if self.wants_settings.take() {
            self.open_settings();
        }
        if self.settings_window.as_mut().is_some_and(|window| window.answer(&self.snapshot, &self.settings)) {
            self.load();
        }
    }

    fn canvas_of(&mut self, surface: &wl_surface::WlSurface) -> Option<&mut Canvas> {
        let popup = self.popup.as_mut().map(|popup| &mut popup.canvas);
        let settings = self.settings_window.as_mut().map(|window| &mut window.canvas);
        self.canvas.iter_mut().chain(popup).chain(settings).find(|canvas| canvas.owns(surface))
    }

    /// The widget only hides while the tray icon can bring it back.
    fn is_hidden(&self) -> bool {
        let by_settings = || self.settings.field("tray").field("hide_widget").is_true();
        self.tray.as_ref().is_some_and(|tray| tray.is_shown) && self.hidden_by_menu.unwrap_or_else(by_settings)
    }

    /// Put the widget where the settings want it, or take it away.
    fn place(&mut self) {
        let place = Place::of(&self.settings);
        if self.is_hidden() {
            self.canvas = None;
            return;
        }
        if self.canvas.is_some() && place == self.place {
            return;
        }
        let level = if place.is_top { Layer::Top } else { Layer::Bottom };
        let vertical = if place.position.starts_with("Bottom") { Anchor::BOTTOM } else { Anchor::TOP };
        let horizontal = if place.position.ends_with("left") { Anchor::LEFT } else { Anchor::RIGHT };
        let surface = self.compositor.create_surface(&self.handle);
        let layer = self.shell.create_layer_surface(&self.handle, surface, level, Some("ai-usage"), None);
        layer.set_anchor(vertical | horizontal);
        layer.set_margin(place.margin, place.margin, place.margin, place.margin);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        let blur = Blur::new(&self.globals, &self.handle, layer.wl_surface());
        self.canvas = Some(Canvas::new(Role::Layer(layer), Some(blur), self.window.clone()));
        self.place = place;
    }

    /// Ask for the size the settings and the contents need, within the screen.
    fn fit(&mut self) {
        let Some(canvas) = &mut self.canvas else { return };
        let sizes = self.outputs.outputs().filter_map(|output| self.outputs.info(&output)?.logical_size);
        let (width, height) = sizes.min_by_key(|(_, height)| *height).unwrap_or((i32::MAX, i32::MAX));
        let margin = 2.0 * self.place.margin.max(8) as f32;
        let area = (width as f32 - margin, height as f32 - margin);
        let zoom = sizing::scale(&self.settings, self.widget.get_cards().row_count(), area);
        let theme = self.widget.global::<Theme>();
        // Text stays legible: 11 pixels, or 9 when the widget is made very small.
        let floor = if zoom >= 0.8499 { 11.0 } else { 9.0 };
        theme.set_small((floor / zoom).clamp(11.0, 14.0));
        let height = (self.widget.get_content_height() * zoom).min(area.1).max(1.0);
        canvas.request(((sizing::WIDTH * zoom).round() as u32, height.round() as u32), zoom);
        theme.set_hair((1.0 / canvas.density()).max(1.0));
    }
}

impl CompositorHandler for State {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, factor: i32) {
        if let Some(canvas) = self.canvas_of(surface) {
            canvas.set_scale(factor);
        }
    }
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl LayerShellHandler for State {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        // A surface that was already replaced can still be reported.
        self.is_closed |= self.canvas.as_ref().is_some_and(|canvas| canvas.owns(layer.wl_surface()));
        self.popup.take_if(|popup| popup.canvas.owns(layer.wl_surface()));
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        if let Some(canvas) = self.canvas_of(layer.wl_surface()) {
            canvas.configure(configure.new_size);
        }
    }
}

impl WindowHandler for State {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.settings_window = None;
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, window: &Window, configure: WindowConfigure, _: u32) {
        if let Some(canvas) = self.canvas_of(window.wl_surface()) {
            let (width, height) = configure.new_size;
            canvas.configure((width.map_or(0, NonZeroU32::get), height.map_or(0, NonZeroU32::get)));
        }
    }
}

impl PointerHandler for State {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        for event in events {
            if let Some(canvas) = self.canvas_of(&event.surface) {
                canvas.point(event);
            }
        }
    }
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(&mut self, _: &Connection, handle: &QueueHandle<Self>, seat: wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seats.get_pointer(handle, &seat).ok();
        }
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = Some(seat.get_keyboard(handle, ()));
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Pointer
            && let Some(pointer) = self.pointer.take()
        {
            pointer.release();
        }
        if capability == Capability::Keyboard
            && let Some(keyboard) = self.keyboard.take()
            && keyboard.version() >= wl_keyboard::REQ_RELEASE_SINCE
        {
            keyboard.release();
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

/// Read directly: the toolkit would need xkbcommon to name keys, and only Escape matters here.
impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        const PRESSED: WEnum<wl_keyboard::KeyState> = WEnum::Value(wl_keyboard::KeyState::Pressed);
        let is_popup = |surface| state.popup.as_ref().is_some_and(|popup| popup.canvas.owns(surface));
        match event {
            wl_keyboard::Event::Leave { surface, .. } if is_popup(&surface) => {
                state.popup = None;
                state.popup_lost_focus = Some(Instant::now());
            }
            // Only the popup takes the keyboard. 1 is `KEY_ESC` in Linux input event codes.
            wl_keyboard::Event::Key { key: 1, state: PRESSED, .. } => state.popup = None,
            _ => {}
        }
    }
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(State);
delegate_layer!(State);
delegate_output!(State);
delegate_pointer!(State);
delegate_registry!(State);
delegate_seat!(State);
delegate_shm!(State);
delegate_xdg_shell!(State);
delegate_xdg_window!(State);
