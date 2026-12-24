//! A Slint platform for one Wayland layer surface: shared memory, no GPU, one event loop.

use std::error::Error;
use std::mem::MaybeUninit;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use quotacore::json::Object;
use quotacore::paths::{data_path, desktop_settings, home_dir, read_object};
use quotacore::time::Stamp;
use quotacore::value::plain_number;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::inotify;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType, TargetPixel};
use slint::platform::{Platform, PointerEventButton, WindowAdapter, WindowEvent, update_timers_and_animations};
use slint::{ComponentHandle, LogicalPosition, Model, PhysicalSize, PlatformError};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{wl_output, wl_pointer, wl_seat, wl_shm, wl_surface};
use smithay_client_toolkit::reexports::client::{Connection, QueueHandle};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind, PointerHandler};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry, delegate_seat, delegate_shm,
    registry_handlers,
};

use crate::blur::Blur;
use crate::desktop::{self, Desktop};
use crate::look::{Look, Surface};
use crate::paint::{Pixel, surface_below};
use crate::{Theme, Widget, model, sizing};

/// `BTN_LEFT` in Linux input event codes.
const LEFT_BUTTON: u32 = 0x110;

struct Backend {
    window: Rc<MinimalSoftwareWindow>,
    started: Instant,
}

impl Platform for Backend {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.started.elapsed()
    }
}

/// Reports when the snapshot has been replaced.
struct Watch(rustix::fd::OwnedFd);

impl Watch {
    fn new(directory: &Path) -> std::io::Result<Self> {
        std::fs::create_dir_all(directory)?;
        let fd = inotify::init(inotify::CreateFlags::NONBLOCK | inotify::CreateFlags::CLOEXEC)?;
        inotify::add_watch(&fd, directory, inotify::WatchFlags::MOVED_TO | inotify::WatchFlags::CLOSE_WRITE)?;
        Ok(Self(fd))
    }

    fn take_change(&self) -> bool {
        let mut buffer = [MaybeUninit::uninit(); 4096];
        let mut reader = inotify::Reader::new(&self.0, &mut buffer);
        let mut is_changed = false;
        while let Ok(event) = reader.next() {
            is_changed |= event.file_name().is_some_and(|name| name.to_bytes() == b"snapshot.json");
        }
        is_changed
    }
}

pub struct State {
    registry: RegistryState,
    seats: SeatState,
    outputs: OutputState,
    shm: Shm,
    pool: SlotPool,
    layer: LayerSurface,
    compositor: CompositorState,
    blur: Blur,
    pointer: Option<wl_pointer::WlPointer>,
    settings: Object,
    surface: Surface,
    window: Rc<MinimalSoftwareWindow>,
    widget: Widget,
    /// Logical size: what was asked for, and what the compositor granted.
    requested: (u32, u32),
    size: Option<(u32, u32)>,
    /// Buffer pixels in a logical pixel, and logical pixels in a design pixel.
    scale: u32,
    zoom: f32,
    desktop: Desktop,
    is_closed: bool,
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init(&connection)?;
    let handle = queue.handle();
    let compositor = CompositorState::bind(&globals, &handle)?;
    let shell = LayerShell::bind(&globals, &handle).map_err(|_| "this desktop does not support layer-shell")?;
    let shm = Shm::bind(&globals, &handle)?;

    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Backend { window: window.clone(), started: Instant::now() }))?;
    let widget = Widget::new()?;
    widget.show()?;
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

    let settings = desktop_settings();
    let linux = settings.field("linux");
    let level = if linux.text("layer") == Some("top") { Layer::Top } else { Layer::Bottom };
    let margin = margin(&settings);
    let position = settings.text("position").unwrap_or("Top right");
    let vertical = if position.starts_with("Bottom") { Anchor::BOTTOM } else { Anchor::TOP };
    let horizontal = if position.ends_with("left") { Anchor::LEFT } else { Anchor::RIGHT };
    let layer = shell.create_layer_surface(&handle, compositor.create_surface(&handle), level, Some("ai-usage"), None);
    layer.set_anchor(vertical | horizontal);
    layer.set_margin(margin, margin, margin, margin);
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);

    let mut state = State {
        registry: RegistryState::new(&globals),
        seats: SeatState::new(&globals, &handle),
        outputs: OutputState::new(&globals, &handle),
        pool: SlotPool::new(340 * 746 * 4, &shm)?,
        shm,
        blur: Blur::new(&globals, &handle, layer.wl_surface()),
        compositor,
        layer,
        pointer: None,
        settings,
        surface: Surface::default(),
        window,
        widget,
        requested: (0, 0),
        size: None,
        scale: 1,
        zoom: 1.0,
        desktop: Desktop::default(),
        is_closed: false,
    };
    let watch = Watch::new(&home_dir())?;
    state.load();
    while !state.is_closed {
        update_timers_and_animations();
        state.fit();
        state.draw()?;
        queue.dispatch_pending(&mut state)?;
        queue.flush()?;
        // Events that arrived meanwhile must be handled before waiting.
        let Some(guard) = queue.prepare_read() else { continue };
        let is_busy = state.widget.get_refreshing();
        // Countdowns change with the minute; a running refresh is checked sooner.
        let wait = if is_busy { 0.2 } else { 60.0 - quotacore::time::epoch_now().rem_euclid(60.0) + 0.05 };
        let wait = Duration::from_secs_f64(wait);
        let wait = slint::platform::duration_until_next_timer_update().map_or(wait, |next| next.min(wait));
        let (is_readable, is_changed, is_idle) = {
            let fd = guard.connection_fd();
            let mut fds = [PollFd::new(&fd, PollFlags::IN), PollFd::new(&watch.0, PollFlags::IN)];
            let timeout = Timespec { tv_sec: wait.as_secs() as i64, tv_nsec: i64::from(wait.subsec_nanos()) };
            let ready = match poll(&mut fds, Some(&timeout)) {
                Err(rustix::io::Errno::INTR) => 0,
                result => result?,
            };
            (!fds[0].revents().is_empty(), !fds[1].revents().is_empty(), ready == 0)
        };
        if is_readable {
            guard.read()?;
        } else {
            drop(guard);
        }
        queue.dispatch_pending(&mut state)?;
        let is_finished = is_busy && !refreshing.load(Ordering::Acquire);
        if is_finished {
            state.widget.set_refreshing(false);
        }
        if (is_changed && watch.take_change()) || is_finished || (is_idle && !is_busy) {
            state.load();
        }
    }
    Ok(())
}

/// The gap to the edges of the screen, in logical pixels.
fn margin(settings: &Object) -> i32 {
    plain_number(settings.field("linux").field("margin")).unwrap_or(12.0).clamp(0.0, 64.0) as i32
}

impl State {
    fn load(&mut self) {
        self.settings = desktop_settings();
        // An unreadable snapshot keeps what is on screen; a missing one shows the empty state.
        let snapshot = match read_object(&data_path("snapshot.json")) {
            Ok(snapshot) => snapshot,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Object::new(),
            Err(_) => return,
        };
        self.desktop = desktop::ask();
        let look = Look::of(&self.settings, &self.desktop);
        look.apply(&self.widget.global::<Theme>());
        self.surface = look.surface;
        self.widget.set_cards(model::cards(&snapshot, &self.settings, &look, Stamp::now()));
        self.widget.set_status(model::status(&snapshot));
        // The surface below the contents is not Slint's, which would see no change.
        self.window.request_redraw();
    }

    /// Ask for the size the settings and the contents need, within the screen.
    fn fit(&mut self) {
        let sizes = self.outputs.outputs().filter_map(|output| self.outputs.info(&output)?.logical_size);
        let (width, height) = sizes.min_by_key(|(_, height)| *height).unwrap_or((i32::MAX, i32::MAX));
        let margin = 2.0 * margin(&self.settings).max(8) as f32;
        let area = (width as f32 - margin, height as f32 - margin);
        let zoom = sizing::scale(&self.settings, self.widget.get_cards().row_count(), area);
        if zoom != self.zoom {
            self.zoom = zoom;
            // Text stays legible: 11 pixels, or 9 when the widget is made very small.
            let floor = if zoom >= 0.8499 { 11.0 } else { 9.0 };
            let theme = self.widget.global::<Theme>();
            theme.set_small((floor / zoom).clamp(11.0, 14.0));
            self.resize();
        }
        let height = (self.widget.get_content_height() * zoom).min(area.1).max(1.0);
        let requested = ((sizing::WIDTH * zoom).round() as u32, height.round() as u32);
        if requested != self.requested {
            self.requested = requested;
            self.layer.set_size(requested.0, requested.1);
            self.layer.commit();
        }
    }

    fn resize(&mut self) {
        self.widget.global::<Theme>().set_hair((1.0 / (self.scale as f32 * self.zoom)).max(1.0));
        let Some((width, height)) = self.size else { return };
        self.window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: self.scale as f32 * self.zoom });
        self.window.set_size(PhysicalSize::new(width * self.scale, height * self.scale));
        self.window.request_redraw();
    }

    fn draw(&mut self) -> Result<(), Box<dyn Error>> {
        let Some((width, height)) = self.size else { return Ok(()) };
        let (width, height) = (width * self.scale, height * self.scale);
        let mut result = Ok(());
        let (zoom, radius) = (self.scale as f32 * self.zoom, self.surface.radius * self.zoom);
        let (pool, surface) = (&mut self.pool, self.layer.wl_surface());
        self.window.draw_if_needed(|renderer| {
            result = pool
                .create_buffer(width as i32, height as i32, width as i32 * 4, wl_shm::Format::Argb8888)
                .map_err(Box::<dyn Error>::from)
                .and_then(|(buffer, canvas)| {
                    let pixels: &mut [Pixel] = bytemuck::cast_slice_mut(canvas);
                    pixels.fill(Pixel::background());
                    renderer.render(pixels, width as usize);
                    surface_below(pixels, width as usize, &self.surface, zoom);
                    self.blur.set(&self.compositor, (width / self.scale, height / self.scale), radius);
                    surface.set_buffer_scale(self.scale as i32);
                    surface.damage_buffer(0, 0, width as i32, height as i32);
                    buffer.attach_to(surface)?;
                    surface.commit();
                    Ok(())
                });
        });
        result
    }
}

impl CompositorHandler for State {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, factor: i32) {
        self.scale = factor.clamp(1, 4) as u32;
        self.resize();
    }
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl LayerShellHandler for State {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.is_closed = true;
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface, configure: LayerSurfaceConfigure, _: u32) {
        let (width, height) = configure.new_size;
        self.size =
            Some((if width == 0 { self.requested.0 } else { width }, if height == 0 { self.requested.1 } else { height }));
        self.resize();
    }
}

impl PointerHandler for State {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        for event in events {
            let position = LogicalPosition::new(event.position.0 as f32 / self.zoom, event.position.1 as f32 / self.zoom);
            let button = PointerEventButton::Left;
            self.window.dispatch_event(match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => WindowEvent::PointerMoved { position },
                PointerEventKind::Leave { .. } => WindowEvent::PointerExited,
                PointerEventKind::Press { button: LEFT_BUTTON, .. } => WindowEvent::PointerPressed { position, button },
                PointerEventKind::Release { button: LEFT_BUTTON, .. } => WindowEvent::PointerReleased { position, button },
                PointerEventKind::Axis { vertical, .. } => {
                    WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y: -vertical.absolute as f32 }
                }
                _ => continue,
            });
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
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Pointer
            && let Some(pointer) = self.pointer.take()
        {
            pointer.release();
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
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
