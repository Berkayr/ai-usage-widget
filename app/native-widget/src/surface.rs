//! A Slint platform for one Wayland layer surface: shared memory, no GPU, one event loop.

use std::cell::{Cell, RefCell};
use std::error::Error;
use std::num::NonZeroU32;
use std::os::fd::AsFd;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use quotacore::json::{Object, Value};
use quotacore::paths::{config_dir, data_path, desktop_settings_path, home_dir, read_object};
use quotacore::time::Stamp;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter, update_timers_and_animations};
use slint::{ComponentHandle, Model, ModelRc, PlatformError, VecModel};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::client::backend::{ReadEventsGuard, WaylandError};
use smithay_client_toolkit::reexports::client::globals::{GlobalList, registry_queue_init};
use smithay_client_toolkit::reexports::client::protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_surface};
use smithay_client_toolkit::reexports::client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind, PointerHandler};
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
use crate::history::{self, History};
use crate::look::{Look, Surface};
use crate::placement::{Edge, Monitor, beside, edges};
use crate::popup_window::{self, PopupWindow, Wish};
use crate::quote::{self, Quotes};
use crate::readout::Readout;
use crate::settings_window::SettingsWindow;
use crate::tray::{Action, Tray};
use crate::watch::Watch;
use crate::{
    Card, Outline, Theme, Widget, consent, limits, model, placement, providers, service, settings, shape, sizing, style,
};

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

/// What a surface cannot change once it exists.
#[derive(Clone, Default, PartialEq)]
struct Place {
    is_top: bool,
    monitor: String,
    monitor_size: (i32, i32),
}

/// A move of the widget by its header. Only an outline moves until the widget is dropped: compositors
/// disagree on what pointer positions are relative to when the surface below the pointer moves.
struct Drag {
    /// Where the pointer took hold.
    from: (f64, f64),
    outline: Option<(Canvas, [Edge; 2])>,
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
    /// The settings as they are in the file, and as the widget shows them.
    saved: Object,
    settings: Object,
    place: Place,
    /// The part of the monitor that panels leave free; None until the compositor told.
    area: Option<(u32, u32)>,
    /// Distances from the left or right and from the top or bottom, and the free room.
    spot: Option<([Edge; 2], [i32; 2])>,
    /// The width of the open panel, and whether it is on the left.
    panel: (i32, bool),
    drag: Option<Drag>,
    look: Surface,
    /// Kept, so that a card that stays also keeps what the user did to it.
    cards: Rc<VecModel<Card>>,
    history: Rc<RefCell<History>>,
    quotes: Rc<RefCell<Quotes>>,
    fitted_quote: quote::Fitted,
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
    /// The time of the snapshot that a refresh failed to replace.
    not_replaced: Option<Value>,
    wants_settings: Rc<Cell<bool>>,
    hiding: Hiding,
    is_closed: bool,
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init(&connection)?;
    let handle = queue.handle();
    let compositor = CompositorState::bind(&globals, &handle)?;
    let shell = LayerShell::bind(&globals, &handle).map_err(|_| crate::NO_LAYERS)?;
    let shm = Shm::bind(&globals, &handle)?;

    let newest = Newest::default();
    slint::platform::set_platform(Box::new(Backend { newest: newest.clone(), started: Instant::now() }))?;
    let widget = Widget::new()?;
    let window = show(&widget, &newest)?;
    widget.global::<Theme>().set_line_factor(150.0 / widget.get_natural_line().max(50.0));
    let refreshing = Arc::new(AtomicBool::new(false));
    let has_failed = Arc::new(AtomicBool::new(false));
    widget.on_refresh({
        let (widget, refreshing, has_failed) = (widget.as_weak(), refreshing.clone(), has_failed.clone());
        move || {
            if refreshing.swap(true, Ordering::AcqRel) {
                return;
            }
            if let Some(widget) = widget.upgrade() {
                widget.set_refreshing(true);
            }
            let (refreshing, has_failed) = (refreshing.clone(), has_failed.clone());
            std::thread::spawn(move || {
                run_refresh(&refreshing, || {
                    // A panic must not leave the result of an earlier refresh.
                    has_failed.store(true, Ordering::Release);
                    let (code, _) = quotacore::cli::embed(&["write".into()], Vec::new());
                    has_failed.store(code != 0, Ordering::Release);
                });
            });
        }
    });

    let wants_settings = Rc::new(Cell::new(false));
    widget.on_open_settings({
        let wants_settings = wants_settings.clone();
        move || wants_settings.set(true)
    });

    widget.on_open_status(|provider| service::open(&provider));

    let quotes = Rc::new(RefCell::new(Quotes::default()));
    widget.on_step_quote({
        let quotes = quotes.clone();
        move |delta| quotes.borrow_mut().step(delta)
    });
    widget.on_open_quote_link({
        let quotes = quotes.clone();
        move || quotes.borrow().open_link()
    });

    consent::connect(&widget);
    let history = history::connect(&widget);
    let cards = Rc::new(VecModel::default());
    widget.set_cards(ModelRc::from(cards.clone()));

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
        saved: Object::new(),
        settings: Object::new(),
        place: Place::default(),
        area: None,
        spot: None,
        panel: (0, false),
        drag: None,
        look: Surface::default(),
        cards,
        history,
        quotes,
        fitted_quote: Default::default(),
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
        not_replaced: None,
        wants_settings,
        globals,
        handle,
        hiding: Hiding::default(),
        is_closed: false,
    };
    let snapshot_watch = Watch::new(&home_dir(), b"snapshot.json")?;
    let choice_watch = Watch::new(&config_dir(), b"config.json")?;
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
        if let Some((outline, _)) = state.drag.as_ref().and_then(|drag| drag.outline.as_ref()) {
            let fill = state.look.line.with_alpha(0.25);
            outline.draw(&mut state.pool, &state.compositor, &Surface { fill, glass: None, curtain: None, ..state.look })?;
        }
        if let Some(popup) = &mut state.popup {
            popup.draw(&mut state.pool, &state.compositor)?;
        }
        if let Some(window) = &mut state.settings_window {
            window.follow_test();
            window.draw(&mut state.pool, &state.compositor)?;
        }
        queue.dispatch_pending(&mut state)?;
        queue.flush()?;
        // Events that arrived meanwhile must be handled before waiting.
        let Some(guard) = queue.prepare_read() else { continue };
        let is_busy = state.widget.get_refreshing();
        let is_testing = state.settings_window.as_ref().is_some_and(SettingsWindow::is_testing);
        // Countdowns change with the minute; a running refresh or test is checked sooner.
        let wait = if is_busy || is_testing || state.quotes.borrow().is_pending() {
            0.2
        } else {
            60.0 - quotacore::time::epoch_now().rem_euclid(60.0) + 0.05
        };
        let wait = Duration::from_secs_f64(wait);
        let wait = slint::platform::duration_until_next_timer_update().map_or(wait, |next| next.min(wait));
        let (is_readable, is_changed, is_called, is_idle) = {
            let fd = guard.connection_fd();
            let mut fds: Vec<PollFd> = [fd.as_fd(), snapshot_watch.as_fd(), settings_watch.as_fd(), choice_watch.as_fd()]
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
                fds[1..4].iter().any(|fd| !fd.revents().is_empty()),
                fds.get(4).is_some_and(|fd| !fd.revents().is_empty()),
                ready == 0,
            )
        };
        if is_readable {
            read_events(guard)?;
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
            let last = state.snapshot.field("generated_at").clone();
            state.not_replaced = has_failed.load(Ordering::Acquire).then_some(last);
        }
        let is_quote_changed = state.quotes.borrow_mut().take_change();
        if is_quote_changed {
            state.update_quote();
        }
        // All are read, so that none stays ready.
        let is_changed = is_changed && (snapshot_watch.take_change() | settings_watch.take_change() | choice_watch.take_change());
        let is_changed = is_changed | state.history.borrow_mut().take_change();
        if is_changed || is_finished || (is_idle && !is_busy) {
            state.load();
        }
    }
    Ok(())
}

/// A panic ends only its own thread, so the refresh must end there too.
fn run_refresh(refreshing: &AtomicBool, collect: impl FnOnce()) {
    struct End<'a>(&'a AtomicBool);
    impl Drop for End<'_> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    let _end = End(refreshing);
    collect();
}

/// A readable socket may hold only the first part of a message; the rest comes with a later read.
fn read_events(guard: ReadEventsGuard) -> Result<(), WaylandError> {
    match guard.read() {
        Err(WaylandError::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock => Ok(()),
        result => result.map(|_| ()),
    }
}

/// Whether the widget hides behind its tray icon.
#[derive(Default)]
struct Hiding {
    by_settings: bool,
    /// What the tray menu last asked for; the settings decide until then.
    by_menu: Option<bool>,
}

impl Hiding {
    fn follow(&mut self, settings: &Object) {
        let tray = settings.field("tray");
        let by_settings = tray.field("hide_widget").is_true();
        if by_settings != self.by_settings || !tray.field("enabled").is_true() {
            self.by_menu = None;
        }
        self.by_settings = by_settings;
    }

    fn is_wanted(&self) -> bool {
        self.by_menu.unwrap_or(self.by_settings)
    }
}

/// An unreadable file keeps what is on screen; a missing one is an empty one.
fn read(path: &Path, last: &mut Object) {
    match read_object(path) {
        Ok(object) => *last = object,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => *last = Object::new(),
        Err(error) => eprintln!("ai-usage-native: {}: {error}", path.display()),
    }
}

/// Reads the file into `saved` and returns what the widget shows of it.
fn read_settings(path: &Path, saved: &mut Object, is_asking: bool) -> Object {
    read(path, saved);
    if is_asking { consent::limited(saved) } else { saved.clone() }
}

impl State {
    /// A snapshot written since then ends the report.
    fn is_refresh_failed(&self) -> bool {
        self.not_replaced.as_ref() == Some(self.snapshot.field("generated_at"))
    }

    fn load(&mut self) {
        let is_asking = consent::is_open();
        self.settings = read_settings(&desktop_settings_path(), &mut self.saved, is_asking);
        read(&data_path("snapshot.json"), &mut self.snapshot);
        if is_asking {
            self.snapshot = Object::new();
        }
        self.desktop = desktop::ask();
        let now = Stamp::now();
        let look = Look::of(&self.settings, &self.desktop);
        look.apply(&self.widget.global::<Theme>());
        consent::show(&self.widget, is_asking, &look);
        self.update_cards(&look, now);
        self.look = look.surface;
        self.look.radius = shape::radius(shape::of(&self.settings)).unwrap_or(self.look.radius);
        self.widget.set_status(model::status(&self.snapshot, self.is_refresh_failed()));
        // The surface below the contents is not Slint's, which would see no change.
        self.window.request_redraw();
        self.quotes.borrow_mut().ask(&self.settings, now);
        self.update_quote();
        self.update_tray(now);
        self.update_popup();
        self.update_settings_window();
    }

    fn update_cards(&mut self, look: &Look, now: Stamp) {
        let providers = shape::chosen(providers::shown(&self.snapshot, &self.settings, now), &self.settings);
        let mut cards = model::cards(&providers, &self.settings, look, now);
        limits::update(&self.widget, &self.snapshot, &providers, &self.settings, now);
        let whole = providers::whole(&self.snapshot, &self.settings, now);
        let view = self.history.borrow_mut().view(&providers, &whole, &mut cards, &self.settings, look, now);
        let cards = shape::show(&self.widget, &providers, cards, &self.settings, view.height);
        self.widget.set_total_weight(cards.iter().map(|card| card.weight).sum::<f32>().max(1.0));
        if self.cards.row_count() == cards.len() {
            cards.into_iter().enumerate().for_each(|(index, card)| self.cards.set_row_data(index, card));
        } else {
            self.cards.set_vec(cards);
        }
        self.widget.set_dots(style::dot_count(&self.settings));
        self.widget.set_history_height(view.height);
        self.widget.set_history_total(view.total.into());
        self.widget.set_has_history_toggle(view.has_toggle);
        self.widget.set_is_panel_left(history::is_panel_left(&self.settings));
        self.widget.set_has_panel(view.panel.is_some());
        self.widget.set_panel(view.panel.unwrap_or_default());
    }

    fn update_tray(&mut self, now: Stamp) {
        self.hiding.follow(&self.settings);
        if !self.settings.field("tray").field("enabled").is_true() {
            self.tray = None;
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
                Action::ToggleWidget => self.hiding.by_menu = Some(!self.is_hidden()),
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
        popup.set_refreshing(self.widget.get_refreshing(), self.is_refresh_failed());
        for wish in popup.take_wishes() {
            match wish {
                Wish::Close => self.popup = None,
                Wish::Refresh => self.widget.invoke_refresh(),
                Wish::OpenSettings => {
                    self.wants_settings.set(true);
                    self.popup = None;
                }
                Wish::ShowWidget => {
                    self.hiding.by_menu = Some(false);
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
        match SettingsWindow::new(window, &self.saved, &self.newest) {
            Ok(window) => self.settings_window = Some(window),
            Err(error) => eprintln!("ai-usage-native: the settings did not open: {error}"),
        }
        self.update_settings_window();
    }

    fn update_settings_window(&mut self) {
        let names = self.monitors().into_iter().map(|monitor| monitor.name).collect();
        if let Some(window) = &mut self.settings_window {
            window.update(&self.snapshot, &self.saved, &self.desktop, names);
        }
    }

    fn answer_settings(&mut self) {
        if self.wants_settings.take() {
            self.open_settings();
        }
        if self.settings_window.as_mut().is_some_and(|window| window.answer(&self.snapshot, &self.saved)) {
            self.load();
        }
    }

    fn update_quote(&self) {
        self.widget.set_has_quote(quote::is_shown(&self.settings));
        self.widget.set_is_quote_on_top(self.settings.text("quotePosition") == Some("top"));
        self.widget.set_quote(self.quotes.borrow().card(&self.settings));
    }

    fn canvas_of(&mut self, surface: &wl_surface::WlSurface) -> Option<&mut Canvas> {
        let popup = self.popup.as_mut().map(|popup| &mut popup.canvas);
        let settings = self.settings_window.as_mut().map(|window| &mut window.canvas);
        let outline = self.drag.as_mut().and_then(|drag| Some(&mut drag.outline.as_mut()?.0));
        self.canvas.iter_mut().chain(popup).chain(settings).chain(outline).find(|canvas| canvas.owns(surface))
    }

    /// The widget only hides while the tray icon can bring it back.
    fn is_hidden(&self) -> bool {
        self.tray.as_ref().is_some_and(|tray| tray.is_shown) && self.hiding.is_wanted()
    }

    /// Put the widget where the settings want it, or take it away.
    fn place(&mut self) {
        let monitors = self.monitors();
        let monitor = placement::monitor(&self.settings, &monitors).filter(|_| !self.is_hidden());
        let Some(monitor) = monitor else {
            self.canvas = None;
            return;
        };
        let is_top = self.settings.field("linux").text("layer") == Some("top");
        let place = Place { is_top, monitor: monitor.name.clone(), monitor_size: monitor.size };
        if self.canvas.is_some() && place == self.place {
            return;
        }
        let level = if is_top { Layer::Top } else { Layer::Bottom };
        let output = self.outputs.outputs().find(|output| self.name(output).as_ref() == Some(&place.monitor));
        let surface = self.compositor.create_surface(&self.handle);
        let layer = self.shell.create_layer_surface(&self.handle, surface, level, Some("ai-usage"), output.as_ref());
        // Without a size of its own, the surface is offered all the room there is.
        layer.set_anchor(Anchor::all());
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();
        let blur = Blur::new(&self.globals, &self.handle, layer.wl_surface());
        self.canvas = Some(Canvas::new(Role::Layer(layer), Some(blur), self.window.clone()));
        (self.area, self.spot, self.drag) = (None, None, None);
        self.place = place;
    }

    fn name(&self, output: &wl_output::WlOutput) -> Option<String> {
        self.outputs.info(output)?.name
    }

    fn monitors(&self) -> Vec<Monitor> {
        let infos = self.outputs.outputs().filter_map(|output| self.outputs.info(&output));
        infos.map(|info| Monitor { name: info.name.unwrap_or_default(), size: info.logical_size.unwrap_or_default() }).collect()
    }

    /// Ask for the size and position that the settings and the contents need, within the free part of the monitor.
    fn fit(&mut self) {
        let (Some(canvas), Some(area)) = (&mut self.canvas, self.area) else { return };
        let margin = placement::margin(&self.settings);
        let most = (area.0 as f32 - 2.0 * margin as f32, area.1 as f32 - 2.0 * margin as f32);
        let is_asking = self.widget.get_choices().row_count() > 0;
        let count =
            if is_asking { consent::ROOM } else { self.cards.row_count().max(self.widget.get_shaped_cards().row_count()) };
        let zoom = sizing::scale(&self.settings, count, self.widget.get_history_height(), most);
        let theme = self.widget.global::<Theme>();
        // Text stays legible: 11 pixels, or 9 when the widget is made very small.
        let floor = if zoom >= 0.8499 { 11.0 } else { 9.0 };
        theme.set_small((floor / zoom).clamp(11.0, 14.0));
        if self.widget.get_has_quote() {
            quote::fit(&self.widget, 11.0f32.max(floor / zoom), &mut self.fitted_quote);
        }
        limits::find_room(&self.widget, zoom, most.1);
        let height = (self.widget.get_content_height() * zoom).min(most.1).max(1.0);
        let gap = if self.widget.get_is_panel_apart() { (shape::GAP * zoom).round() } else { 0.0 };
        let panel = if self.widget.get_has_panel() { history::panel_width(zoom, most.0) + gap } else { 0.0 };
        self.widget.set_panel_width(panel / zoom);
        let size = (
            (shape::size(self.widget.get_shape(), count).map_or(sizing::WIDTH, |size| size.0) * zoom).round() as u32,
            height.round() as u32,
        );

        // The cards stay where they are while the panel is open beside them.
        let room = [area.0 as i32 - size.0 as i32, area.1 as i32 - size.1 as i32];
        let edges = edges(&self.settings, placement::ratios(&self.settings), room);
        let is_panel_left = self.widget.get_is_panel_left();
        let panel = panel.round() as i32;
        self.widget.set_is_low(edges[1].is_far);
        let own = (size.0, (self.widget.get_shaped_height() * zoom).round() as u32);
        let radius = (theme.get_window_radius(), self.look.radius);
        let sides = [is_panel_left, edges[1].is_far];
        canvas.parts = shape::beside_panel(own, (panel as u32, gap as u32, size.1), radius, sides);
        let is_moved = self.spot.is_none_or(|(last, _)| last != edges) || self.panel != (panel, is_panel_left);
        self.panel = (panel, is_panel_left);
        self.spot = Some((edges, room));
        if is_moved {
            canvas.put(beside(edges, self.panel));
        }
        canvas.request((size.0 + panel as u32, size.1), zoom);
        if is_moved {
            canvas.commit();
        }
        // Slint cuts a border that rounding leaves just below one pixel.
        theme.set_hair((1.001 / canvas.density()).max(1.0));
    }

    /// Follow the pointer that holds the widget by its header.
    fn drag(&mut self, event: &PointerEvent) {
        match event.kind {
            PointerEventKind::Press { .. } if self.widget.get_is_held() && self.can_move() => {
                self.drag = Some(Drag { from: event.position, outline: None });
            }
            PointerEventKind::Motion { .. } => {
                let (Some(mut drag), Some((spot, room))) = (self.drag.take(), self.spot) else { return };
                let moved = [event.position.0 - drag.from.0, event.position.1 - drag.from.1];
                if drag.outline.is_none() && moved[0].hypot(moved[1]) > 3.0 {
                    drag.outline = self.outline().map(|canvas| (canvas, spot));
                }
                if let Some((canvas, at)) = &mut drag.outline {
                    let part = |axis: usize| placement::part(f64::from(spot[axis].offset(room[axis])) + moved[axis], room[axis]);
                    *at = edges(&self.settings, (part(0), part(1)), room);
                    canvas.put(beside(*at, self.panel));
                    canvas.commit();
                }
                self.drag = Some(drag);
            }
            PointerEventKind::Release { .. } => {
                let Some(((_, at), (_, room))) = self.drag.take().and_then(|drag| drag.outline).zip(self.spot) else { return };
                let part = |axis: usize| placement::part(at[axis].offset(room[axis]).into(), room[axis]);
                let edits = settings::moved(&self.settings, &self.place.monitor, (part(0), part(1)));
                if let Err(error) = settings::save(&desktop_settings_path(), edits) {
                    eprintln!("ai-usage-native: the position was not saved: {error}");
                }
                self.load();
            }
            _ => {}
        }
    }

    fn outline(&self) -> Option<Canvas> {
        let output = self.outputs.outputs().find(|output| self.name(output).as_ref() == Some(&self.place.monitor));
        let surface = self.compositor.create_surface(&self.handle);
        let layer = self.shell.create_layer_surface(&self.handle, surface, Layer::Top, Some("ai-usage-outline"), output.as_ref());
        let component = Outline::new().ok()?;
        let window = show(&component, &self.newest).ok()?;
        let mut canvas = Canvas::new(Role::Layer(layer), None, window);
        let (size, zoom) = self.canvas.as_ref()?.requested();
        canvas.request(size, zoom);
        canvas.parts = self.canvas.as_ref()?.parts.clone();
        Some(canvas)
    }

    fn can_move(&self) -> bool {
        self.settings.field("lockPosition") == &Value::Bool(false)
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
        // The monitor is gone; `place` looks for another one.
        self.canvas.take_if(|canvas| canvas.owns(layer.wl_surface()));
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
        let is_widget = self.canvas.as_ref().is_some_and(|canvas| canvas.owns(layer.wl_surface()));
        if is_widget && self.area.is_none() {
            self.area = Some(configure.new_size);
        } else if let Some(canvas) = self.canvas_of(layer.wl_surface()) {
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
            if self.canvas.as_ref().is_some_and(|canvas| canvas.owns(&event.surface)) {
                self.drag(event);
                // The widget never takes the keyboard, so the popup keeps the focus.
                self.popup.take_if(|_| matches!(event.kind, PointerEventKind::Press { .. }));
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

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::os::unix::net::UnixStream;

    use super::*;

    #[test]
    fn the_provider_list_never_ends_up_in_the_settings() {
        let path = std::env::temp_dir().join(format!("ai-usage-first-start-{}.json", std::process::id()));
        let original = r#"{"shape":"circle","sizeMode":"auto","quoteEnabled":true}"#;
        std::fs::write(&path, original).unwrap();
        let mut saved = Object::new();
        let shown = read_settings(&path, &mut saved, true);
        assert_eq!((shown.text("shape"), shown.text("sizeMode")), (Some("portrait"), Some("fixed")));

        // The settings window changes two values and undoes them.
        let edits = vec![("shape", "square".into()), ("historyEnabled", true.into())];
        crate::settings::save(&path, edits).unwrap();
        crate::settings::restore(&path, &saved, &["shape", "historyEnabled"].into()).unwrap();
        let mut undone = Object::new();
        read(&path, &mut undone);
        assert_eq!(undone.text("shape"), Some("circle"));
        assert!(!undone.contains("historyEnabled"));

        // The list closes while the file cannot be read.
        std::fs::write(&path, "{ broken").unwrap();
        let shown = read_settings(&path, &mut saved, false);
        std::fs::remove_file(&path).unwrap();
        assert_eq!((shown.text("shape"), shown.field("quoteEnabled").is_true()), (Some("circle"), true));
    }

    #[test]
    fn a_changed_setting_replaces_what_the_tray_menu_asked_for() {
        let settings = |hides: bool| {
            let tray = Object::new().with("enabled", true).with("hide_widget", hides);
            Object::new().with("tray", tray)
        };
        let mut hiding = Hiding::default();
        hiding.follow(&settings(false));
        hiding.by_menu = Some(false);
        hiding.follow(&settings(false));
        assert_eq!(hiding.by_menu, Some(false));
        hiding.follow(&settings(true));
        assert!(hiding.is_wanted());
        hiding.by_menu = Some(false);
        hiding.follow(&settings(true));
        assert!(!hiding.is_wanted());
        hiding.follow(&Object::new());
        assert_eq!(hiding.by_menu, None);
    }

    #[test]
    fn a_panic_while_collecting_ends_the_refresh() {
        let refreshing = Arc::new(AtomicBool::new(true));
        let shared = refreshing.clone();
        let thread = std::thread::spawn(move || run_refresh(&shared, || panic!("expected by the test")));
        assert!(thread.join().is_err());
        assert!(!refreshing.load(Ordering::Acquire));
    }

    #[test]
    fn half_a_message_does_not_end_the_widget() {
        let (ours, mut compositor) = UnixStream::pair().unwrap();
        let connection = Connection::from_socket(ours).unwrap();
        let queue = connection.new_event_queue::<State>();
        // wl_display.delete_id for an id that was never used: object 1, 12 bytes, opcode 1.
        let message = [1u32, 12 << 16 | 1, 99].map(u32::to_ne_bytes).concat();
        for part in [&message[..6], &message[6..]] {
            compositor.write_all(part).unwrap();
            read_events(queue.prepare_read().unwrap()).unwrap();
        }
        drop(compositor);
        assert!(read_events(queue.prepare_read().unwrap()).is_err());
    }
}
