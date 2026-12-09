use super::*;
use std::sync::{Mutex, OnceLock};
static CURRENT: OnceLock<Mutex<Settings>> = OnceLock::new();
static PREVIEWS: std::sync::LazyLock<Mutex<std::collections::HashMap<String, Settings>>> = std::sync::LazyLock::new(Mutex::default);
static PREVIEWING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CloseState {
    Idle,
    Destroying,
    Reopen,
}

#[cfg(target_os = "linux")]
thread_local! {
    // Linux Settings lifecycle operations run on the UI thread.
    static CLOSE_STATE: std::cell::Cell<CloseState> = const { std::cell::Cell::new(CloseState::Idle) };
}

#[cfg(target_os = "linux")]
fn defer_open(state: &std::cell::Cell<CloseState>) -> bool {
    if state.get() == CloseState::Idle {
        return false;
    }
    state.set(CloseState::Reopen);
    true
}

pub fn initialize() { let _ = CURRENT.set(Mutex::new(load_settings())); }
pub fn current() -> Settings { CURRENT.get_or_init(|| Mutex::new(load_settings())).lock().unwrap_or_else(|e| e.into_inner()).clone() }
pub fn current_for(label: &str) -> Settings {
    if let Some(settings) = PREVIEWS.lock().unwrap_or_else(|e| e.into_inner()).get(label) { return settings.clone(); }
    let root = current();
    widgets::id_from_label(label).and_then(|id| widgets::effective(&root, id)).unwrap_or(root)
}
pub(crate) fn clear_preview(label: &str) {
    PREVIEWS.lock().unwrap_or_else(|e| e.into_inner()).remove(label);
}

#[tauri::command]
pub(crate) fn save_history_panel(window: tauri::WebviewWindow, open: bool) -> Result<(), String> {
    if is_previewing() { return Ok(()); }
    let id = widgets::id_from_label(window.label())?;
    let path = settings_path();
    let saved = fs::read(&path).unwrap_or_default();
    let root = if saved.is_empty() { load_settings() } else { parse_settings(&saved) };
    let mut widget = widgets::effective(&root, id)?;
    if widget.history.history_panel_open == open { return Ok(()); }
    widget.history.history_panel_open = open;
    let updated = widgets::split(&root, id, &widget)?;
    private_write(path, encode_settings(&updated, &saved).map_err(|error| error.to_string())?)?;
    *CURRENT.get_or_init(|| Mutex::new(load_settings())).lock().unwrap_or_else(|e| e.into_inner()) = updated.clone();
    for (label, target) in window.app_handle().webview_windows() {
        let Ok(target_id) = widgets::id_from_label(&label) else { continue; };
        let (Ok(before), Ok(after)) = (widgets::effective(&root, target_id), widgets::effective(&updated, target_id)) else { continue; };
        let value = after.history.history_panel_open;
        if before.history.history_panel_open == value { continue; }
        if let Some(preview) = PREVIEWS.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&label) {
            preview.history.history_panel_open = value;
        }
        if target_id != id {
            let _ = target.emit_to(&label, "history-panel-open", value);
        }
    }
    Ok(())
}
pub fn set_preview(app: &tauri::AppHandle, settings: Settings) -> Result<(), String> {
    user_palettes::validate(&settings.user_palettes)?;
    let windows = app.webview_windows();
    let previous: std::collections::HashMap<_, _> = windows.keys()
        .filter(|label| widgets::id_from_label(label).is_ok())
        .map(|label| (label.clone(), current_for(label)))
        .collect();
    #[cfg(windows)]
    let new_privacy = (current().privacy != settings.privacy).then_some(settings.privacy.hide_account);
    *CURRENT.get_or_init(|| Mutex::new(load_settings())).lock().unwrap_or_else(|e| e.into_inner()) = settings;
    #[cfg(windows)]
    if let Some(hide_account) = new_privacy {
        update_taskbar_snapshot(read_snapshot(), hide_account);
    }
    PREVIEWS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    crate::tray::update_settings(app, &current());
    apply_previews(windows.into_keys(), |label| {
        if let Some(before) = previous.get(&label) {
            if widgets::id_from_label(&label).and_then(|id| widgets::effective(&current(), id)).is_ok() {
                apply_preview(app, current_for(&label), &label, before)?;
            }
        }
        Ok(())
    })
}

fn apply_previews(
    labels: impl IntoIterator<Item = String>,
    mut apply: impl FnMut(String) -> Result<(), String>,
) -> Result<(), String> {
    let mut result = Ok(());
    for label in labels {
        result = result.and(apply(label));
    }
    result
}
pub fn is_previewing() -> bool { PREVIEWING.load(std::sync::atomic::Ordering::Relaxed) }
#[tauri::command]
pub fn settings_open() -> bool { is_previewing() }
fn apply_preview(app: &tauri::AppHandle, mut settings: Settings, label: &str, before: &Settings) -> Result<(), String> {
    user_palettes::validate(&settings.user_palettes)?;
    settings.taskbar.color_mode=settings.color_mode.clone();
    settings.taskbar.dot_count=settings.dot_count;
    if label == widgets::MAIN_ID {
        *CURRENT.get_or_init(|| Mutex::new(load_settings())).lock().unwrap_or_else(|e| e.into_inner()) = settings.clone();
    }
    PREVIEWS.lock().unwrap_or_else(|e| e.into_inner()).insert(label.into(), settings.clone());
    if let Some(window) = app.get_webview_window(label) {
        #[cfg(target_os = "windows")]
        window_effects::apply(&window, &settings.theme)?;
        shape_region::request(&window);
        // Let resize_widget place size-only previews without reading a stale X11 allocation.
        if placement::settings_changed(before, &settings) {
            let target = window.clone(); let value = settings.clone();
            window.run_on_main_thread(move || { let _ = placement::apply(&target, &value); }).map_err(|e|e.to_string())?;
        }
        window.emit_to(label, "settings-preview", &settings).map_err(|e| e.to_string())?;
    }
    #[cfg(windows)] if label == widgets::MAIN_ID { taskbar::update_settings(settings.taskbar, settings.limit_visibility, load_settings().show_extra_windows); }
    Ok(())
}
#[tauri::command]
pub fn preview_settings(app: tauri::AppHandle, settings: Settings, widget_id: Option<String>, root_settings: Option<Settings>) -> Result<(), String> {
    let label = widgets::label(widget_id.as_deref())?;
    let mut root = root_settings.unwrap_or_else(current);
    root.provider_preview = settings.provider_preview.clone();
    let id = widgets::id_from_label(&label)?;
    widgets::effective(&root, id)?;
    let settings = if id == widgets::MAIN_ID { settings } else {
        widgets::effective(&widgets::split(&root, id, &settings)?, id)?
    };
    let previous = current();
    if previous.privacy != root.privacy || previous.status_badge != root.status_badge {
        return set_preview(&app, root);
    }
    crate::tray::update_settings(&app, if id == widgets::MAIN_ID { &settings } else { &root });
    apply_preview(&app, settings, &label, &current_for(&label))
}
// Close only after the frontend has resolved Save / Discard / Cancel.
#[tauri::command]
pub fn finish_settings(app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if CLOSE_STATE.get() != CloseState::Idle {
        return Ok(());
    }
    set_preview(&app, load_settings())?;
    if let Some(window) = app.get_webview_window("settings") {
        #[cfg(target_os = "linux")]
        {
            CLOSE_STATE.set(CloseState::Destroying);
            if let Err(error) = window.destroy() {
                CLOSE_STATE.set(CloseState::Idle);
                return Err(error.to_string());
            }
        }
        #[cfg(not(target_os = "linux"))]
        window.hide().map_err(|e| e.to_string())?;
    }
    PREVIEWING.store(false, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

#[cfg(debug_assertions)]
fn test_position() -> Option<(f64, f64)> {
    let value = std::env::var("AI_USAGE_SETTINGS_TEST_POSITION").ok()?;
    parse_test_position(&value)
}

#[cfg(debug_assertions)]
fn parse_test_position(value: &str) -> Option<(f64, f64)> {
    let (x, y) = value.split_once(',')?;
    let (x, y) = (x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?);
    (x.is_finite() && y.is_finite()).then_some((x, y))
}

#[tauri::command(async)]
pub fn open_settings(app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let handle = app.clone();
        widgets::on_main(&app, move || show_settings(handle))
    }
    #[cfg(not(target_os = "linux"))]
    {
        show_settings(app)
    }
}

fn show_settings(app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if CLOSE_STATE.with(defer_open) {
        return Ok(());
    }
    if let Some(window) = app.get_webview_window("settings") {
        if !window.is_visible().map_err(|e| e.to_string())? {
            PREVIEWING.store(true, std::sync::atomic::Ordering::Relaxed);
            window.emit("settings-reopened", ()).map_err(|e| e.to_string())?;
        }
        window.unminimize().map_err(|e| e.to_string())?;
        window.show().map_err(|e| e.to_string())?;
        #[cfg(debug_assertions)] eprintln!("settings-soak-reused");
        return window.set_focus().map_err(|e| e.to_string());
    }
    // Lazy creation: the widget alone never pays for a second webview.
    let builder = tauri::WebviewWindowBuilder::new(&app, "settings", tauri::WebviewUrl::App("index.html?settings".into()))
        .title("AI Usage · Settings").inner_size(900., 680.).min_inner_size(400., 480.)
        .decorations(true).resizable(true).skip_taskbar(false).center();
    #[cfg(debug_assertions)]
    let builder = if let Some((x, y)) = test_position() { builder.position(x, y) } else { builder };
    let window = builder.build().map_err(|e| e.to_string())?;
    #[cfg(target_os = "linux")]
    linux::configure_webview(&window);
    PREVIEWING.store(true, std::sync::atomic::Ordering::Relaxed);
    #[cfg(debug_assertions)] eprintln!("settings-soak-created");
    let handle = app.clone();
    window.on_window_event(move |event| match event {
        // Also protect the lazy webview while its JS close listener initializes.
        tauri::WindowEvent::CloseRequested { api, .. } => api.prevent_close(),
        tauri::WindowEvent::Destroyed => {
            #[cfg(target_os = "linux")]
            match CLOSE_STATE.get() {
                CloseState::Idle => {}
                CloseState::Destroying => {
                    CLOSE_STATE.set(CloseState::Idle);
                    return;
                }
                CloseState::Reopen => {
                    let app = handle.clone();
                    // Let the event loop finish tearing down the old webview first.
                    gtk::glib::idle_add_local_once(move || {
                        CLOSE_STATE.set(CloseState::Idle);
                        if let Err(error) = show_settings(app) {
                            eprintln!("Could not reopen Settings: {error}");
                        }
                    });
                    return;
                }
            }
            PREVIEWING.store(false, std::sync::atomic::Ordering::Relaxed);
            let _ = set_preview(&handle, load_settings());
        }
        _ => {}
    });
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn open_during_destroy_records_one_reopen() {
    let state = std::cell::Cell::new(CloseState::Idle);
    assert!(!defer_open(&state));
    state.set(CloseState::Destroying);
    assert!(defer_open(&state));
    assert!(defer_open(&state));
    assert_eq!(state.get(), CloseState::Reopen);
}

#[cfg(test)]
#[test]
fn failed_preview_still_updates_the_remaining_widgets() {
    let mut visited = Vec::new();
    let result = apply_previews(["widget-one".into(), "main".into(), "widget-two".into()], |label| {
        let result = if label == "main" { Ok(()) } else { Err(label.clone()) };
        visited.push(label);
        result
    });
    assert_eq!(visited, ["widget-one", "main", "widget-two"]);
    assert_eq!(result, Err("widget-one".into()));
}

#[cfg(all(test, debug_assertions))]
#[test]
fn debug_position_accepts_signed_coordinates_and_rejects_non_finite_values() {
    assert_eq!(parse_test_position(" -1920, 12.5 "), Some((-1920.0, 12.5)));
    for invalid in ["", "12", "1,2,3", "2,", "NaN,0", "1,inf", "-inf,2"] {
        assert_eq!(parse_test_position(invalid), None, "{invalid}");
    }
}

// Opt-in debug instrumentation for the isolated native memory regression only.
// No command listener, file watcher or timer is created in normal operation.
#[cfg(debug_assertions)]
pub fn start_soak(app: tauri::AppHandle) {
    let cycles=std::env::var("AI_USAGE_SETTINGS_SOAK_CYCLES").ok().and_then(|s|s.parse::<u32>().ok()).unwrap_or(0).min(4);
    if cycles==0 {return;}
    thread::spawn(move || {
        // Warm up the second webview before the 30-second memory baseline.
        thread::sleep(Duration::from_secs(15));
        let warm=app.clone();let _=app.run_on_main_thread(move || {let _=open_settings(warm);});
        thread::sleep(Duration::from_secs(4));
        let warm=app.clone();let _=app.run_on_main_thread(move || {if warm.get_webview_window("settings").is_some() {let _=finish_settings(warm.clone());}});
        thread::sleep(Duration::from_secs(16));
        for cycle in 0..cycles {
            let open=app.clone();let _=app.run_on_main_thread(move || {
                if open_settings(open.clone()).is_ok() {eprintln!("settings-soak-open {}",cycle);}
                // Real monitor callbacks use this same bounded debounce path.
                for _ in 0..20 {placement::monitor_changed(open.clone());}
            });
            thread::sleep(Duration::from_secs(4));
            let close=app.clone();let _=app.run_on_main_thread(move || {if finish_settings(close).is_ok() {eprintln!("settings-soak-close {}",cycle);}});
            thread::sleep(Duration::from_secs(16));
        }
    });
}
