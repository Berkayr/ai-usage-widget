//! Asks the compositor to blur the desktop below the widget.

use smithay_client_toolkit::compositor::{CompositorState, Region};
use smithay_client_toolkit::reexports::client::globals::GlobalList;
use smithay_client_toolkit::reexports::client::protocol::wl_surface::WlSurface;
use smithay_client_toolkit::reexports::client::{QueueHandle, delegate_noop};
use smithay_client_toolkit::reexports::protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1;
use smithay_client_toolkit::reexports::protocols::ext::background_effect::v1::client::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1;
use wayland_protocols_plasma::blur::client::org_kde_kwin_blur::OrgKdeKwinBlur;
use wayland_protocols_plasma::blur::client::org_kde_kwin_blur_manager::OrgKdeKwinBlurManager;

use crate::paint::rounded_rows;
use crate::surface::State;

/// The standard protocol, or the one KDE Plasma had before it.
pub enum Blur {
    Standard(ExtBackgroundEffectSurfaceV1),
    Plasma(OrgKdeKwinBlur),
    Unsupported,
}

impl Blur {
    pub fn new(globals: &GlobalList, handle: &QueueHandle<State>, surface: &WlSurface) -> Self {
        if let Ok(manager) = globals.bind::<ExtBackgroundEffectManagerV1, _, _>(handle, 1..=1, ()) {
            return Self::Standard(manager.get_background_effect(surface, handle, ()));
        }
        match globals.bind::<OrgKdeKwinBlurManager, _, _>(handle, 1..=1, ()) {
            Ok(manager) => Self::Plasma(manager.create(surface, handle, ())),
            Err(_) => Self::Unsupported,
        }
    }

    /// Takes effect with the next commit of the surface. The size is in logical pixels.
    pub fn set(&self, compositor: &CompositorState, size: (u32, u32), radius: f32) {
        let Ok(region) = Region::new(compositor) else { return };
        for (left, top, width) in rounded_rows(size.0 as i32, size.1 as i32, radius) {
            region.add(left, top, width, 1);
        }
        match self {
            Self::Standard(effect) => effect.set_blur_region(Some(region.wl_region())),
            Self::Plasma(blur) => {
                blur.set_region(Some(region.wl_region()));
                blur.commit();
            }
            Self::Unsupported => {}
        }
    }
}

// Whether blur is switched on makes no difference here: a region is ignored while it is off.
delegate_noop!(State: ignore ExtBackgroundEffectManagerV1);
delegate_noop!(State: ignore ExtBackgroundEffectSurfaceV1);
delegate_noop!(State: ignore OrgKdeKwinBlurManager);
delegate_noop!(State: ignore OrgKdeKwinBlur);
