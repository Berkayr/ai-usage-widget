//! The window that the tray icon opens, in the corner of the screen nearest to the icon.

use std::cell::RefCell;
use std::error::Error;
use std::rc::Rc;

use quotacore::json::Object;
use quotacore::time::Stamp;
use slint::{ComponentHandle, SharedString};
use smithay_client_toolkit::compositor::CompositorState;
use smithay_client_toolkit::output::OutputInfo;
use smithay_client_toolkit::reexports::client::protocol::wl_output::WlOutput;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, LayerSurface};
use smithay_client_toolkit::shm::slot::SlotPool;

use crate::canvas::{Canvas, Role};
use crate::desktop::Desktop;
use crate::look::{Look, Surface};
use crate::surface::{Newest, show};
use crate::{Popup, Theme, popup, service};

const WIDTH: u32 = 340;
const MARGIN: i32 = 8;

/// What the user asked for in the popup.
pub enum Wish {
    Close,
    Refresh,
    ShowWidget,
    OpenSettings,
    Select(SharedString),
}

pub struct Spot {
    pub output: Option<WlOutput>,
    corner: Anchor,
    height: f32,
}

/// The screen and corner nearest to a click, or else the bottom right of the first screen.
pub fn spot(outputs: Vec<(OutputInfo, WlOutput)>, at: Option<(i32, i32)>) -> Spot {
    let area = |info: &OutputInfo| Some((info.logical_position?, info.logical_size?));
    let outputs = outputs.into_iter().filter_map(|(info, output)| Some((area(&info)?, output)));
    let distance = |((x, y), (width, height)): ((i32, i32), (i32, i32))| {
        at.map(|at| {
            let dx = i64::from(at.0 - at.0.clamp(x, x + width.max(0)));
            let dy = i64::from(at.1 - at.1.clamp(y, y + height.max(0)));
            dx * dx + dy * dy
        })
    };
    let Some((((x, y), (width, height)), output)) = outputs.min_by_key(|(area, _)| distance(*area)) else {
        return Spot { output: None, corner: Anchor::BOTTOM | Anchor::RIGHT, height: f32::MAX };
    };
    Spot { output: Some(output), corner: corner(at.map(|at| (at.0 - x, at.1 - y)), (width, height)), height: height as f32 }
}

fn corner(at: Option<(i32, i32)>, (width, height): (i32, i32)) -> Anchor {
    let (x, y) = at.unwrap_or((width, height));
    let horizontal = if x < width / 2 { Anchor::LEFT } else { Anchor::RIGHT };
    horizontal | if y <= height / 2 { Anchor::TOP } else { Anchor::BOTTOM }
}

pub struct PopupWindow {
    pub canvas: Canvas,
    pub selected: SharedString,
    popup: Popup,
    look: Surface,
    wishes: Rc<RefCell<Vec<Wish>>>,
    /// Room on the screen.
    height: f32,
}

impl PopupWindow {
    pub fn new(layer: LayerSurface, spot: &Spot, newest: &Newest) -> Result<Self, Box<dyn Error>> {
        layer.set_anchor(spot.corner);
        layer.set_margin(MARGIN, MARGIN, MARGIN, MARGIN);
        layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
        let popup = Popup::new()?;
        let window = show(&popup, newest)?;
        let wishes = Rc::new(RefCell::new(Vec::new()));
        let wish = |make: fn() -> Wish| {
            let wishes = wishes.clone();
            move || wishes.borrow_mut().push(make())
        };
        popup.on_dismiss(wish(|| Wish::Close));
        popup.on_refresh(wish(|| Wish::Refresh));
        popup.on_open_settings(wish(|| Wish::OpenSettings));
        popup.on_open_widget(wish(|| Wish::ShowWidget));
        popup.on_select({
            let wishes = wishes.clone();
            move |provider| wishes.borrow_mut().push(Wish::Select(provider))
        });
        popup.on_open_status(|provider| service::open(&provider));
        let height = spot.height - MARGIN as f32;
        let canvas = Canvas::new(Role::Layer(layer), None, window);
        Ok(Self { canvas, selected: SharedString::new(), popup, look: Surface::default(), wishes, height })
    }

    pub fn update(&mut self, snapshot: &Object, settings: &Object, desktop: &Desktop) {
        let look = Look::solid(settings, desktop);
        look.apply(&self.popup.global::<Theme>());
        self.popup.set_view(popup::view(snapshot, settings, &self.selected, &look, Stamp::now()));
        self.look = look.surface;
        self.canvas.window.request_redraw();
    }

    pub fn set_refreshing(&self, is_refreshing: bool, has_failed: bool) {
        self.popup.set_refreshing(is_refreshing);
        self.popup.set_refresh_failed(has_failed);
    }

    pub fn take_wishes(&self) -> Vec<Wish> {
        self.wishes.take()
    }

    pub fn draw(&mut self, pool: &mut SlotPool, compositor: &CompositorState) -> Result<(), Box<dyn Error>> {
        let height = self.popup.get_content_height().clamp(260.0, 520.0).min(self.height).max(1.0);
        self.canvas.request((WIDTH, height.ceil() as u32), 1.0);
        self.canvas.draw(pool, compositor, &self.look)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_in_the_corner_nearest_to_the_icon() {
        let screen = (1920, 1080);
        assert_eq!(corner(Some((1700, 1060)), screen), Anchor::BOTTOM | Anchor::RIGHT);
        assert_eq!(corner(Some((30, 10)), screen), Anchor::TOP | Anchor::LEFT);
        assert_eq!(corner(None, screen), Anchor::BOTTOM | Anchor::RIGHT);
    }
}
