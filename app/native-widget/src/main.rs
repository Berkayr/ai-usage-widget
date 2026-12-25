//! Experimental quota widget for Wayland desktops with layer-shell (KDE Plasma, wlroots).
//! One process draws the snapshot on the CPU, without a web view, GTK or the GPU.
#![deny(unsafe_code)]

mod blocks;
mod blur;
mod canvas;
mod consent;
mod curtain;
mod custom;
mod desktop;
mod dial;
mod history;
mod limits;
mod logo;
mod look;
mod model;
mod paint;
mod placement;
mod popup;
mod popup_window;
mod providers;
mod quote;
mod readout;
mod service;
mod settings;
mod settings_window;
mod shape;
mod sizing;
mod style;
mod surface;
mod tray;
mod tray_icon;
mod usage;
mod watch;

use std::process::ExitCode;

slint::include_modules!();

fn main() -> ExitCode {
    let collects = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("--collect") => true,
        Some(_) => {
            eprintln!(
                "usage: ai-usage-native [--collect]\n  --collect  refresh the quota data itself instead of only showing it"
            );
            return ExitCode::from(2);
        }
    };
    // Held until the process ends.
    let _window = match quotacore::paths::claim_window() {
        Ok(Some(claim)) => Some(claim),
        Ok(None) => {
            eprintln!("AI Usage is already open");
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("ai-usage-native: could not check for another window: {error}");
            None
        }
    };
    if collects {
        let interval = quotacore::config::load_or_default().interval.clamp(30, 86_400) as u64;
        // Embedded, so that notifications use a thread and not a second copy of this program.
        std::thread::spawn(move || quotacore::console::embed(Vec::new(), || quotacore::collector::daemon(interval)));
    }
    match surface::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ai-usage-native: {error}");
            ExitCode::FAILURE
        }
    }
}
