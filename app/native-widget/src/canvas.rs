//! One surface on the screen and the Slint window that is drawn on it.

use std::error::Error;
use std::rc::Rc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, TargetPixel};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{LogicalPosition, PhysicalSize};
use smithay_client_toolkit::compositor::CompositorState;
use smithay_client_toolkit::reexports::client::protocol::{wl_shm, wl_surface::WlSurface};
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::LayerSurface;
use smithay_client_toolkit::shm::slot::SlotPool;

use crate::blur::Blur;
use crate::look::Surface;
use crate::paint::{Pixel, surface_below};

/// `BTN_LEFT` in Linux input event codes.
const LEFT_BUTTON: u32 = 0x110;

pub struct Canvas {
    pub layer: LayerSurface,
    pub blur: Blur,
    pub window: Rc<MinimalSoftwareWindow>,
    /// Logical size: what was asked for, and what the compositor granted.
    requested: (u32, u32),
    size: Option<(u32, u32)>,
    /// Buffer pixels in a logical pixel, and logical pixels in a design pixel.
    scale: u32,
    zoom: f32,
}

impl Canvas {
    pub fn new(layer: LayerSurface, blur: Blur, window: Rc<MinimalSoftwareWindow>) -> Self {
        Self { layer, blur, window, requested: (0, 0), size: None, scale: 1, zoom: 1.0 }
    }

    pub fn owns(&self, surface: &WlSurface) -> bool {
        self.layer.wl_surface() == surface
    }

    /// Buffer pixels in a design pixel.
    pub fn density(&self) -> f32 {
        self.scale as f32 * self.zoom
    }

    /// Ask for a size, in logical pixels.
    pub fn request(&mut self, size: (u32, u32), zoom: f32) {
        if zoom != self.zoom {
            self.zoom = zoom;
            self.resize();
        }
        if size != self.requested {
            self.requested = size;
            self.layer.set_size(size.0, size.1);
            self.layer.commit();
        }
    }

    /// The compositor granted a size; zero leaves it to the requested one.
    pub fn configure(&mut self, (width, height): (u32, u32)) {
        let (own_width, own_height) = self.requested;
        self.size = Some((if width == 0 { own_width } else { width }, if height == 0 { own_height } else { height }));
        self.resize();
    }

    pub fn set_scale(&mut self, factor: i32) {
        self.scale = factor.clamp(1, 4) as u32;
        self.resize();
    }

    fn resize(&mut self) {
        let Some((width, height)) = self.size else { return };
        self.window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: self.density() });
        self.window.set_size(PhysicalSize::new(width * self.scale, height * self.scale));
        self.window.request_redraw();
    }

    pub fn draw(&self, pool: &mut SlotPool, compositor: &CompositorState, look: &Surface) -> Result<(), Box<dyn Error>> {
        let Some(logical) = self.size else { return Ok(()) };
        let (width, height) = (logical.0 * self.scale, logical.1 * self.scale);
        let mut result = Ok(());
        let surface = self.layer.wl_surface();
        self.window.draw_if_needed(|renderer| {
            result = pool
                .create_buffer(width as i32, height as i32, width as i32 * 4, wl_shm::Format::Argb8888)
                .map_err(Box::<dyn Error>::from)
                .and_then(|(buffer, canvas)| {
                    let pixels: &mut [Pixel] = bytemuck::cast_slice_mut(canvas);
                    pixels.fill(Pixel::background());
                    renderer.render(pixels, width as usize);
                    surface_below(pixels, width as usize, look, self.density());
                    self.blur.set(compositor, logical, look.radius * self.zoom);
                    surface.set_buffer_scale(self.scale as i32);
                    surface.damage_buffer(0, 0, width as i32, height as i32);
                    buffer.attach_to(surface)?;
                    surface.commit();
                    Ok(())
                });
        });
        result
    }

    pub fn point(&self, event: &PointerEvent) {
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
            _ => return,
        });
    }
}
