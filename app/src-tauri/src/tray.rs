mod model;
#[cfg(target_os = "linux")]
mod sni;
#[cfg(windows)]
mod windows;

use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicBool, Ordering},
        Once,
    },
    time::{Duration, Instant},
};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{Emitter, Manager, WebviewWindow};

use crate::{placement, read_snapshot, settings_window, widgets, Settings};

const POPUP: &str = "tray-popup";
const SIZE: (u32, u32) = (340, 520);
const MIN_HEIGHT: u32 = 260;
static TRAY_ENABLED: AtomicBool = AtomicBool::new(false);
static WIDGET_HIDDEN: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum TrayStyle {
    #[default]
    Percent,
    Ring,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct TraySettings {
    pub(crate) enabled: bool,
    provider: String,
    style: TrayStyle,
    pub(crate) hide_widget: bool,
}

impl Default for TraySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: "auto".into(),
            style: TrayStyle::Percent,
            hide_widget: false,
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Open,
    Toggle,
    Refresh,
    Settings,
    Widget,
    Quit,
}

const MENU: [(&str, Action); 5] = [
    ("Open popup", Action::Open),
    ("Refresh", Action::Refresh),
    ("Settings", Action::Settings),
    ("Show/Hide widget", Action::Widget),
    ("Quit", Action::Quit),
];

#[derive(PartialEq)]
struct Display {
    percent: Option<f64>,
    style: TrayStyle,
    tooltip: String,
}

#[derive(Default)]
struct State {
    settings: Settings,
    display: Option<Display>,
    snapshot: Option<Value>,
    available: bool,
    manual_hide: Option<bool>,
    opening: bool,
    popup_point: Option<(i32, i32)>,
    popup_height: u32,
    blurred: Option<Instant>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

#[cfg(any(windows, target_os = "linux"))]
fn unavailable(reason: &str) {
    static LOGGED: std::sync::Once = std::sync::Once::new();
    LOGGED.call_once(|| {
        eprintln!("AI Usage: tray unavailable ({reason}); the desktop widget stays available.")
    });
}

pub(crate) fn widget_hidden() -> bool {
    WIDGET_HIDDEN.load(Ordering::Relaxed)
}

pub(crate) fn start(app: &tauri::AppHandle) {
    #[cfg(windows)]
    windows::register_menu(app);
    update_settings(app, &settings_window::current());
}

fn poll(app: &tauri::AppHandle) {
    static START: Once = Once::new();
    let app = app.clone();
    START.call_once(|| {
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(3));
            if TRAY_ENABLED.load(Ordering::Relaxed) {
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || {
                    if !TRAY_ENABLED.load(Ordering::Relaxed) { return; }
                    #[cfg(target_os = "linux")]
                    sni::poll_watcher(&handle);
                    reconcile(&handle);
                });
            }
        });
    });
}

pub(crate) fn update_settings(app: &tauri::AppHandle, settings: &Settings) {
    let (handle, settings) = (app.clone(), settings.clone());
    let _ = app.run_on_main_thread(move || {
        let enabled = settings.tray.enabled;
        let was_enabled = TRAY_ENABLED.swap(enabled, Ordering::Relaxed);
        if enabled {
            poll(&handle);
        }
        STATE.with_borrow_mut(|state| {
            if state.settings.tray.enabled != enabled
                || state.settings.tray.hide_widget != settings.tray.hide_widget
            {
                state.manual_hide = None;
            }
            state.settings = settings.clone();
            if enabled != was_enabled {
                state.snapshot = enabled.then(read_snapshot).flatten();
            }
        });
        reconcile(&handle);
        #[cfg(target_os = "linux")]
        if enabled && !was_enabled { sni::poll_watcher(&handle); }
        let _ = handle.emit_to(POPUP, "settings-preview", &settings);
    });
}

pub(crate) fn update_snapshot(app: &tauri::AppHandle, snapshot: Option<&Value>) {
    if !TRAY_ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let (handle, snapshot) = (app.clone(), snapshot.cloned());
    let _ = app.run_on_main_thread(move || {
        STATE.with_borrow_mut(|state| {
            if state.settings.tray.enabled {
                state.snapshot = snapshot;
            }
        });
        reconcile(&handle);
    });
}

fn reconcile(app: &tauri::AppHandle) {
    let display = STATE.with_borrow(|state| {
        if !state.settings.tray.enabled {
            return None;
        }
        let snapshot = state.snapshot.as_ref().unwrap_or(&Value::Null);
        let now = Utc::now();
        let options = model::providers(snapshot, &state.settings);
        let percent =
            model::choice(&options, &state.settings, snapshot, now).and_then(|provider| {
                model::usage(
                    provider,
                    model::primary(provider, &state.settings),
                    snapshot,
                    now,
                )
            });
        Some(Display {
            percent,
            style: state.settings.tray.style,
            tooltip: model::tooltip(&options, &state.settings, snapshot, now),
        })
    });
    let changed = STATE.with_borrow(|state| state.display != display);
    #[cfg(target_os = "linux")]
    let available = sni::reconcile(app, display.as_ref(), changed);
    #[cfg(windows)]
    let available = windows::reconcile(app, display.as_ref(), changed);
    #[cfg(not(any(windows, target_os = "linux")))]
    let available = false;

    STATE.with_borrow_mut(|state| {
        state.display = display;
        state.available = available;
    });
    if !available {
        if let Some(window) = app.get_webview_window(POPUP) {
            let _ = window.destroy();
        }
    }
    sync_widget(app);
}

fn sync_widget(app: &tauri::AppHandle) {
    let hide = STATE.with_borrow(|state| {
        state.available && state.manual_hide.unwrap_or(state.settings.tray.hide_widget)
    });
    if WIDGET_HIDDEN.swap(hide, Ordering::Relaxed) == hide {
        return;
    }
    for (label, window) in app.webview_windows() {
        if widgets::id_from_label(&label).is_err() {
            continue;
        }
        if let Err(error) = placement::apply(&window, &settings_window::current_for(&label)) {
            eprintln!("Could not restore widget visibility ({label}): {error}");
        }
    }
}

fn action(app: &tauri::AppHandle, action: Action, point: Option<(i32, i32)>) {
    match action {
        Action::Open | Action::Toggle | Action::Refresh => open_popup(app, action, point),
        Action::Settings => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = settings_window::open_settings(app) {
                    eprintln!("Could not open Settings: {error}");
                }
            });
        }
        Action::Widget => {
            STATE.with_borrow_mut(|state| state.manual_hide = Some(!widget_hidden()));
            sync_widget(app);
        }
        Action::Quit => app.exit(0),
    }
}

fn open_popup(app: &tauri::AppHandle, action: Action, point: Option<(i32, i32)>) {
    if let Some(window) = app.get_webview_window(POPUP) {
        match action {
            Action::Toggle => {
                let _ = window.destroy();
            }
            Action::Refresh => {
                let _ = window.emit_to(POPUP, "tray-refresh", ());
            }
            _ => {
                let _ = window.set_focus();
            }
        }
        return;
    }
    let start = STATE.with_borrow_mut(|state| {
        if !state.available
            || state.opening
            || matches!(action, Action::Toggle)
                && state
                    .blurred
                    .is_some_and(|time| time.elapsed() < Duration::from_millis(220))
        {
            return false;
        }
        state.opening = true;
        state.popup_point = point;
        state.popup_height = MIN_HEIGHT;
        true
    });
    if !start {
        return;
    }
    let app = app.clone();
    // WebView2 window construction must not block the native event thread.
    std::thread::spawn(move || {
        let url = if matches!(action, Action::Refresh) {
            "index.html?tray-popup&refresh"
        } else {
            "index.html?tray-popup"
        };
        let result =
            tauri::WebviewWindowBuilder::new(&app, POPUP, tauri::WebviewUrl::App(url.into()))
                .title("AI Usage · Tray")
                .inner_size(SIZE.0.into(), MIN_HEIGHT.into())
                .decorations(false)
                .transparent(true)
                .background_color(tauri::window::Color(0, 0, 0, 0))
                .resizable(false)
                .skip_taskbar(true)
                .always_on_top(true)
                .visible(false)
                .build()
                .map_err(|error| error.to_string());
        let _ = app.run_on_main_thread(move || {
            STATE.with_borrow_mut(|state| state.opening = false);
            match result {
                Ok(window) if STATE.with_borrow(|state| state.available) => {
                    #[cfg(target_os = "linux")]
                    {
                        crate::linux::configure_webview(&window);
                        let _ = window.set_background_color(Some(tauri::window::Color(0, 0, 0, 0)));
                    }
                    if let Err(error) = present(&window) {
                        let _ = window.destroy();
                        eprintln!("Could not show tray popup: {error}");
                    }
                }
                Ok(window) => {
                    let _ = window.destroy();
                }
                Err(error) => eprintln!("Could not create tray popup: {error}"),
            }
        });
    });
}

fn position(area: &placement::Monitor, size: (u32, u32), point: Option<(i32, i32)>) -> (i32, i32) {
    let (x, y, w, h) = (area.x, area.y, area.width as i32, area.height as i32);
    let (pw, ph) = (size.0 as i32, size.1 as i32);
    let (right, bottom) = (x + (w - pw).max(0), y + (h - ph).max(0));
    let Some((px, py)) = point else {
        return (
            right,
            if area.detected_top > area.detected_bottom {
                y
            } else {
                bottom
            },
        );
    };
    let top = if py > y + h / 2 {
        py.saturating_sub(ph + 8)
    } else {
        py.saturating_add(8)
    };
    (
        px.saturating_sub(pw / 2).clamp(x, right),
        top.clamp(y, bottom),
    )
}

fn popup_monitor(window: &WebviewWindow, point: Option<(i32, i32)>) -> Option<placement::Monitor> {
    let monitors = placement::monitors(window);
    let closest = point.and_then(|(px, py)| {
        monitors.iter().min_by_key(|area| {
            let (right, bottom) = (area.x + area.width as i32, area.y + area.height as i32);
            let dx = i128::from(px) - i128::from(px.clamp(area.x, right));
            let dy = i128::from(py) - i128::from(py.clamp(area.y, bottom));
            dx * dx + dy * dy
        })
    });
    closest
        .or_else(|| monitors.iter().find(|area| area.primary))
        .or_else(|| monitors.first())
        .cloned()
}

fn present(window: &WebviewWindow) -> Result<(), String> {
    let target = window.clone();
    let focused = AtomicBool::new(false);
    window.on_window_event(move |event| match event {
        tauri::WindowEvent::Focused(true) => focused.store(true, Ordering::Relaxed),
        tauri::WindowEvent::Focused(false) if focused.load(Ordering::Relaxed) => {
            STATE.with_borrow_mut(|state| state.blurred = Some(Instant::now()));
            let _ = target.destroy();
        }
        _ => {}
    });
    let (point, height) = STATE.with_borrow(|state| (state.popup_point, state.popup_height));
    size_popup(window, point, height, true)?;
    window
        .show()
        .and_then(|()| window.set_focus())
        .map_err(|error| error.to_string())
}

fn popup_size(area: &placement::Monitor, height: u32, scale: f64) -> (u32, u32) {
    let pixels = |logical| (f64::from(logical) * scale).round() as u32;
    (pixels(SIZE.0).clamp(1, area.width.max(1)), pixels(height).clamp(1, area.height.max(1)))
}

fn size_popup(window: &WebviewWindow, point: Option<(i32, i32)>, height: u32, initial: bool) -> Result<(), String> {
    let Some(area) = popup_monitor(window, point) else {
        return window
            .set_size(tauri::LogicalSize::new(SIZE.0, height))
            .map_err(|error| error.to_string());
    };
    // GTK monitor geometry and resize requests both use logical pixels.
    let scale = if cfg!(target_os = "linux") { 1. } else { area.scale };
    let size = popup_size(&area, height, scale);
    let origin = position(&area, size, point);
    #[cfg(target_os = "linux")]
    crate::linux::place_tray_popup(window, &area, origin, size, initial);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = initial;
        window
            .set_position(tauri::PhysicalPosition::new(origin.0, origin.1))
            .and_then(|()| window.set_size(tauri::PhysicalSize::new(size.0, size.1)))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn resize_popup(window: WebviewWindow, height: u32) -> Result<(), String> {
    if window.label() != POPUP {
        return Err("Not the tray popup".into());
    }
    let height = height.clamp(MIN_HEIGHT, SIZE.1);
    let (point, opening) = STATE.with_borrow_mut(|state| {
        state.popup_height = height;
        (state.popup_point, state.opening)
    });
    if opening {
        return Ok(());
    }
    size_popup(&window, point, height, false)
}

#[tauri::command(async)]
pub(crate) fn get_tray_settings(window: WebviewWindow) -> Result<Settings, String> {
    if window.label() != POPUP {
        return Err("Not the tray popup".into());
    }
    let app = window.app_handle().clone();
    widgets::on_main(&app, || {
        Ok(STATE.with_borrow(|state| state.settings.clone()))
    })
}

#[tauri::command]
pub(crate) fn close_popup(window: WebviewWindow) -> Result<(), String> {
    if window.label() != POPUP {
        return Err("Not the tray popup".into());
    }
    window.destroy().map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) fn show_widget(window: WebviewWindow) -> Result<(), String> {
    if window.label() != POPUP {
        return Err("Not the tray popup".into());
    }
    let app = window.app_handle().clone();
    app.clone()
        .run_on_main_thread(move || {
            STATE.with_borrow_mut(|state| state.manual_hide = Some(false));
            sync_widget(&app);
            let _ = window.destroy();
        })
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn old_settings_keep_tray_disabled_and_parse_explicit_settings() {
        assert_eq!(crate::parse_settings(b"{}").tray, TraySettings::default());
        let repaired = crate::parse_settings(br#"{"tray":{"enabled":true,"style":"invalid"}}"#);
        assert!(repaired.tray.enabled);
        assert_eq!(repaired.tray.style, TrayStyle::Percent);
        let settings = crate::parse_settings(
            br#"{"tray":{"enabled":true,"provider":"codex","style":"ring","hide_widget":true}}"#,
        );
        assert_eq!(
            serde_json::to_value(settings).unwrap()["tray"],
            json!({"enabled":true,"provider":"codex","style":"ring","hide_widget":true})
        );
    }

    #[test]
    fn position_clamps_to_reserved_work_area_with_signed_origin() {
        let area = placement::Monitor {
            x: -1200,
            y: 30,
            width: 1200,
            height: 900,
            detected_top: 30,
            ..Default::default()
        };
        assert_eq!(position(&area, SIZE, Some((-1190, 0))), (-1200, 30));
        assert_eq!(position(&area, SIZE, Some((-1, 960))), (-340, 410));
        assert_eq!(position(&area, SIZE, None), (-340, 30));
        assert_eq!(position(&area, (1400, 960), Some((-1, 960))), (-1200, 30));
    }

    #[test]
    fn popup_size_scales_content_and_clamps_to_the_work_area() {
        let area = placement::Monitor {
            x: -420,
            y: 30,
            width: 420,
            height: 480,
            ..Default::default()
        };
        let short = popup_size(&area, MIN_HEIGHT, 1.5);
        assert_eq!(short, (420, 390));
        assert_eq!(popup_size(&area, SIZE.1, 1.5), (420, 480));
        assert_eq!(position(&area, short, Some((-10, 518))), (-420, 120));
    }
}
