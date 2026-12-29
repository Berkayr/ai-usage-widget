#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod host_webkit;
#[cfg(target_os = "linux")]
mod native_widget;
#[cfg(windows)]
mod taskbar;
#[cfg(windows)]
mod autostart;
use notify::{RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
mod snapshot_watch;
mod display_privacy;
mod collector;
#[cfg(target_os = "linux")]
mod native;
mod history_export;
mod notifications;
mod runtime;
mod migration;
mod placement;
mod widgets;
#[cfg(target_os="linux")]
mod work_area;
mod settings_window;
mod tray;
mod user_palettes;
mod shape_region;
#[cfg(any(target_os = "windows", target_os = "linux"))]
mod window_effects;
#[cfg(target_os = "linux")]
mod linux_blur;
use std::io::{self, Write};
use std::{fs, path::{Path, PathBuf}, sync::{Mutex, atomic::{AtomicU64, Ordering}}, thread, time::{Duration, Instant}};
use tauri::{Emitter, Manager};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    tray: tray::TraySettings,
    notifications: notifications::NotificationSettings,
    status_badge: StatusBadgeSettings,
    privacy: PrivacySettings,
    #[serde(default, skip_serializing_if="Vec::is_empty", deserialize_with="widgets::deserialize")]
    widgets: Vec<widgets::Widget>,
    #[serde(default, flatten)] history: HistorySettings,
    #[serde(default, rename="userPalettes", deserialize_with="user_palettes::deserialize")]
    user_palettes: Vec<user_palettes::UserPalette>,
    // Reasons by setting, for the settings window; never written to the file.
    #[serde(skip_deserializing, rename="loadErrors", skip_serializing_if="std::collections::BTreeMap::is_empty")]
    load_errors: std::collections::BTreeMap<String, String>,
    // Lists whose unreadable entries the user deleted in the settings window.
    #[serde(rename="discardUnreadable", skip_serializing_if="Vec::is_empty")]
    discard_unreadable: Vec<String>,
    #[serde(rename="sizeMode")] size_mode: String,
    #[serde(rename="fitFraction")] fit_fraction: f64,
    #[serde(rename="fitFineTune")] fit_fine_tune: f64,
    #[serde(rename="reservedTop")] reserved_top: Option<u32>,
    #[serde(rename="reservedBottom")] reserved_bottom: Option<u32>,
    #[serde(rename="providerOrder")] provider_order: Vec<String>,
    #[serde(rename="hiddenProviders")] hidden_providers: Vec<String>,
    #[serde(rename="featuredProvider")] featured_provider: Option<String>,
    #[serde(rename="featuredPosition")] featured_position: Option<String>,
    #[serde(rename="showForecast")] show_forecast: bool,
    #[serde(rename="showPaceMarker")] show_pace_marker: bool,
    #[serde(rename="showPaceDelta")] show_pace_delta: bool,
    #[serde(rename="localResetTime")] local_reset_time: bool,
    #[serde(rename="nativeCollector")] native_collector: bool,
    #[serde(rename="reactorMotion")] reactor_motion: bool, #[serde(rename="quoteEnabled")] quote_enabled: bool, #[serde(rename="quoteMode")] quote_mode: String, #[serde(default="default_quote_position", rename="quotePosition")] quote_position: String, #[serde(rename="quoteNavigation")] quote_navigation: bool, #[serde(default, rename="providerColors")] provider_colors: std::collections::BTreeMap<String,String>, #[serde(default, rename="widgetProviders")] widget_providers: Option<Vec<String>>, #[serde(default, rename="providerPreview")] provider_preview: Option<Vec<String>>, #[serde(default, rename="placementEditing")] placement_editing: bool, theme: String, #[serde(default, rename="stripLayoutVersion", skip_serializing_if="is_zero_layout_version")] strip_layout_version: u8, #[serde(default)] shape: Shape, #[serde(rename="colorMode")] color_mode: String, #[serde(rename="dotCount")] dot_count: u8, #[serde(default, rename="matchPhysicalSize")] match_physical_size: bool, #[serde(rename="accentEdge")] accent_edge: String, #[serde(default="default_fit_height", rename="lockPosition")] lock_position: bool, #[serde(default)] placement: placement::Placement, #[cfg(target_os = "linux")] #[serde(default)] linux: linux::Options, #[cfg(not(target_os = "linux"))] #[serde(default="default_linux_options")] linux: serde_json::Value, #[serde(default="default_auto")] appearance: String, palette: String, accent: Option<String>, background: Option<String>, #[serde(rename="widgetOpacity")] widget_opacity: u8, #[serde(rename="backgroundOpacity")] background_opacity: u8, #[serde(default="default_fit_height")] #[serde(rename="fitHeight")] fit_height: bool, #[serde(default="default_scale", deserialize_with="deserialize_scale")] scale: f64, #[serde(default, rename="sizePreset")] size_preset: Option<String>, #[serde(default, rename="fineTune")] fine_tune: Option<f64>, #[serde(default="default_position")] position: String, #[serde(default, rename="showExtraWindows")] show_extra_windows: bool, #[serde(default, rename="limitVisibility", deserialize_with="deserialize_limit_visibility")] limit_visibility: std::collections::BTreeMap<String, bool>, #[serde(default, rename="separatePools")] separate_pools: bool, #[serde(default)] taskbar: TaskbarSettings }
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct StatusBadgeSettings { enabled: bool }

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct PrivacySettings { hide_account: bool }

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all="lowercase")]
pub(crate) enum Shape { #[default] Portrait, Landscape, Square, Circle, Pill, Strip }
#[cfg(not(target_os = "linux"))]
fn default_linux_options() -> serde_json::Value { serde_json::json!({"layer":"bottom","margin":12,"monitor":null}) }
fn is_zero_layout_version(version: &u8) -> bool { *version == 0 }
fn default_auto() -> String { "auto".into() }
fn default_fit_height() -> bool { true } fn default_scale() -> f64 { 100.0 } fn default_position() -> String { "Top right".into() }
fn default_quote_position() -> String { "bottom".into() }
fn normalize_scale(scale: f64) -> f64 {
    if scale.is_finite() { scale.clamp(10.0, 300.0) } else { default_scale() }
}
fn deserialize_scale<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    // JSON encodes non-finite JavaScript numbers as null.
    Ok(normalize_scale(Option::<f64>::deserialize(deserializer)?.unwrap_or_else(default_scale)))
}
fn deserialize_limit_visibility<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<std::collections::BTreeMap<String, bool>, D::Error> {
    let raw = Option::<serde_json::Map<String, Value>>::deserialize(deserializer)?.unwrap_or_default();
    let mut out = std::collections::BTreeMap::new();
    for (key, value) in raw {
        if out.len() >= 256 { break; }
        if key.is_empty() || key.len() > 128 || key.chars().any(char::is_control) { continue; }
        if let Some(flag) = value.as_bool() {
            out.insert(key, flag);
        }
    }
    Ok(out)
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all="camelCase")]
struct HistorySettings { history_enabled: bool, history_mode: String, history_cost: bool, history_models: bool, history_heatmap: bool, history_machines: bool, history_panel_open: bool, history_panel_layout: String }
impl Default for HistorySettings { fn default() -> Self { Self { history_enabled:true, history_mode:"card".into(), history_cost:true, history_models:true, history_heatmap:true, history_machines:false, history_panel_open:false, history_panel_layout:"stacked".into() } } }
impl Default for Settings { fn default() -> Self { Self { tray: Default::default(), notifications: Default::default(), status_badge: Default::default(), privacy: Default::default(), widgets: vec![], strip_layout_version: 0, history: HistorySettings::default(), user_palettes: vec![], load_errors: Default::default(), discard_unreadable: vec![], size_mode: "fixed".into(), fit_fraction: 1., fit_fine_tune: 100., reserved_top: None, reserved_bottom: None, provider_order: vec![], hidden_providers: vec![], featured_provider: None, featured_position: None, reactor_motion: false, quote_enabled: false, quote_mode: "qotd".into(), quote_position: default_quote_position(), quote_navigation: true, provider_colors: Default::default(), widget_providers: None, provider_preview: None, placement_editing: false, theme: "system".into(), shape: Shape::default(), color_mode: "calm".into(), dot_count: 20, match_physical_size: false, accent_edge: "off".into(), lock_position: true, placement: Default::default(), #[cfg(target_os = "linux")] linux: linux::Options::default(), #[cfg(not(target_os = "linux"))] linux: default_linux_options(), appearance: default_auto(), palette: "signal-orange".into(), accent: None, background: None, widget_opacity: 100, background_opacity: 100, fit_height: true, scale: 100.0, size_preset: None, fine_tune: None, position: "Top right".into(), show_extra_windows: false, show_forecast: true, show_pace_marker: true, show_pace_delta: false, local_reset_time: false, native_collector: true, limit_visibility: Default::default(), separate_pools: false, taskbar: TaskbarSettings::default() } } }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all="camelCase")]
struct TaskbarSettings { enabled: bool, providers: Vec<String>, window: String, show_bars: bool, offset_x: i32, style: String, theme: String, color_mode: String, dot_count: u8 }
impl Default for TaskbarSettings {
    fn default() -> Self { Self { enabled: false, providers: vec!["claude".into(), "codex".into(), "gemini".into()], window: "session".into(), show_bars: false, offset_x: 0, style: "transparent".into(), theme: default_auto(), color_mode: "calm".into(), dot_count: 20 } }
}
#[derive(Clone, Serialize)]
struct SnapshotEvent { snapshot: Option<Value> }

fn expand_home(path: &Path) -> PathBuf {
    if let Ok(relative) = path.strip_prefix("~") {
        if let Some(home) = dirs::home_dir() {
            if relative.as_os_str().is_empty() {
                return home;
            }
            return home.join(relative);
        }
    }
    path.to_path_buf()
}

fn state_override(value: &std::ffi::OsStr) -> Option<PathBuf> {
    if value.is_empty() { return None; }
    std::path::absolute(expand_home(Path::new(value))).ok()
}

// The collector runs from another directory, so both sides need the same absolute path.
fn normalize_state_override() {
    let Some(value) = std::env::var_os("QUOTACORE_HOME") else { return };
    match state_override(&value) {
        Some(path) => std::env::set_var("QUOTACORE_HOME", path),
        None => std::env::remove_var("QUOTACORE_HOME"),
    }
}

fn snapshot_path() -> PathBuf {
    if let Some(home) = std::env::var_os("QUOTACORE_HOME") {
        return expand_home(Path::new(&home)).join("snapshot.json");
    }
    #[cfg(target_os = "windows")] { return std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| dirs::data_local_dir().unwrap_or_else(|| dirs::home_dir().unwrap())).join("quotacore").join("snapshot.json"); }
    #[cfg(not(target_os = "windows"))] { std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|| dirs::home_dir().unwrap().join(".local").join("state")).join("quotacore").join("snapshot.json") }
}
fn settings_path() -> PathBuf {
    // Windows known folders ignore HOME/APPDATA overrides; isolate debug CI explicitly.
    #[cfg(debug_assertions)]
    if let Some(root) = std::env::var_os("AI_USAGE_TEST_CONFIG_HOME") {
        return PathBuf::from(root).join("ai-usage/settings.json");
    }
    dirs::config_dir().unwrap_or_else(|| dirs::home_dir().unwrap()).join("ai-usage").join("settings.json")
}
fn window_state_filename(label: &str) -> Result<String, String> {
    let id = widgets::id_from_label(label)?;
    Ok(if id == widgets::MAIN_ID { "window.json".into() } else { format!("window-{id}.json") })
}
fn window_path(label: &str) -> Result<PathBuf, String> {
    Ok(settings_path().parent().unwrap().join(window_state_filename(label)?))
}
fn read_snapshot() -> Option<Value> { fs::read(snapshot_path()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()) }
const COLLECTOR_TIMEOUT: u64 = 120;
fn collector_command(operation: &str, extra: &[String]) -> Result<std::process::Command, String> {
    let root = runtime::resources()?;
    let runtime = runtime::select(root)?;
    let mut command = runtime.collector(root, operation, extra);
    command.env("AI_USAGE_DESKTOP_SETTINGS", settings_path());
    if matches!(operation, "write" | "notify") {
        command.env("QUOTACORE_DESKTOP_SETTINGS", settings_path());
    }
    Ok(command)
}
/// Run a collector operation in this process or, when that is turned off or unavailable, with Python.
fn collector_output(operation: &str, extra: &[String], timeout: u64, input: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    let deadline = Duration::from_secs(timeout);
    #[cfg(target_os = "linux")]
    if native::is_enabled() {
        return native::run(operation, extra, deadline, input);
    }
    collector::run_with_input(collector_command(operation, extra)?, deadline, input)
}
fn collector(operation: &str, extra: &[String]) -> Result<Value, String> {
    let bytes = collector_output(operation, extra, COLLECTOR_TIMEOUT, None)?;
    if bytes.is_empty() { Ok(Value::Null) } else { serde_json::from_slice(&bytes).map_err(|_| "Collector returned invalid JSON".into()) }
}
#[tauri::command]
async fn get_runtime_diagnostics() -> Result<Value, String> {
    run_collector_worker("Diagnostics worker unavailable", || collector("doctor", &[])).await
}

async fn run_collector_worker(
    unavailable: &'static str,
    collect: impl FnOnce() -> Result<Value, String> + Send + 'static,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(collect)
        .await
        .map_err(|_| unavailable.to_string())?
}

#[tauri::command]
async fn get_queue(window: tauri::WebviewWindow) -> Result<Value, String> {
    if window.label() != "settings" || !cfg!(target_os = "linux") {
        return Err("Queue status is available in Linux Settings".into());
    }
    tauri::async_runtime::spawn_blocking(|| collector("queue", &["list".into(), "--summary".into()]))
        .await
        .map_err(|_| "Queue worker unavailable".to_string())?
}

fn quote_if_enabled(settings: Settings, collect: impl FnOnce(&str, &[String]) -> Result<Value, String>) -> Result<Value, String> {
    if !settings.quote_enabled || matches!(settings.shape, Shape::Pill | Shape::Strip) {
        return Ok(json!({"status":"disabled","cards":[]}));
    }
    let mode = settings.quote_mode;
    if !["qotd","born","died","on-this-day","mixed"].contains(&mode.as_str()) { return Err("Unknown quote mode".into()); }
    collect("quote", &["--json".into(),"--mode".into(),mode])
}
#[tauri::command]
async fn get_quote(window: tauri::WebviewWindow) -> Result<Value, String> {
    let settings = settings_window::current_for(window.label());
    tauri::async_runtime::spawn_blocking(move || quote_if_enabled(settings, collector)).await.map_err(|_| "Quote worker unavailable".to_string())?
}
type RefreshResult = Result<Option<Value>, String>;
type RefreshRun = (Instant, RefreshResult);
static LAST_REFRESH: Mutex<Option<RefreshRun>> = Mutex::new(None);

fn refresh_with(last: &Mutex<Option<RefreshRun>>, requested: Instant, collect: impl FnOnce() -> RefreshResult) -> RefreshResult {
    let mut last = last.lock().unwrap_or_else(|error| error.into_inner());
    // A run already underway at request time may have loaded an older provider configuration.
    if let Some((started, result)) = &*last {
        if *started > requested { return result.clone(); }
    }
    *last = None;
    let started = Instant::now();
    let result = collect();
    *last = Some((started, result.clone()));
    result
}

fn refresh(requested: Instant) -> RefreshResult {
    refresh_with(&LAST_REFRESH, requested, || {
        let events = collector("write", &["--notification-batch".into()])?;
        notifications::enqueue(events);
        Ok(read_snapshot())
    })
}
async fn collect_provider_config(operation: &'static str, args: Vec<String>) -> Result<Value, String> {
    static PROVIDER_CONFIG_LOCK: Mutex<()> = Mutex::new(());
    run_collector_worker("Provider config worker unavailable", move || {
        // Serialize the collector's read-modify-write operations on provider config.
        let _guard = PROVIDER_CONFIG_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        collector(operation, &args)
    })
    .await
}

#[tauri::command]
async fn get_provider_config() -> Result<Value, String> {
    collect_provider_config("provider-config", Vec::new()).await
}
#[tauri::command]
async fn configure_providers(app: tauri::AppHandle, providers: Vec<String>) -> Result<(), String> {
    const IDS: &[&str] = &["claude", "codex", "gemini", "copilot", "openrouter", "deepseek", "jetbrains", "zai", "moonshot", "siliconflow", "openai_admin", "anthropic_admin"];
    if providers.iter().any(|id| !IDS.contains(&id.as_str())) { return Err("Unknown provider".into()); }
    collect_provider_config("configure", providers).await?;
    let _=app.emit("provider-config-changed", ());
    Ok(())
}
#[tauri::command]
async fn set_local_history(app: tauri::AppHandle, enabled: bool, provider: Option<String>) -> Result<(), String> {
    let provider = provider.unwrap_or_else(|| "claude".into());
    if !["claude", "codex", "gemini"].contains(&provider.as_str()) { return Err("Unknown history provider".into()); }
    let mode = if enabled { "on" } else { "off" };
    collect_provider_config("local-history", vec![mode.into(), "--provider".into(), provider]).await?;
    let _=app.emit("provider-config-changed", ());
    Ok(())
}
#[tauri::command]
async fn export_history(window: tauri::WebviewWindow, format: String) -> Result<Value, String> {
    if window.label() != "settings" {
        return Err("History export is available in Settings".into());
    }
    if !["csv", "json"].contains(&format.as_str()) {
        return Err("Unknown history export format".into());
    }
    run_collector_worker("History export worker unavailable", move || history_export::save(&window, &format)).await
}
#[tauri::command]
async fn set_reset_grants(app: tauri::AppHandle, enabled: bool) -> Result<(), String> {
    let mode = if enabled { "on" } else { "off" };
    collect_provider_config("reset-grants", vec![mode.into()]).await?;
    let _=app.emit("provider-config-changed", ());
    Ok(())
}
fn private_write(path: PathBuf, bytes: Vec<u8>) -> Result<(), String> {
    private_publish(&path, |file| file.write_all(&bytes), |temporary, target| {
        fs::rename(temporary, target)
    }).map_err(|error| error.to_string())
}

fn private_publish(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
    publish: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    let invalid_path = || io::Error::new(io::ErrorKind::InvalidInput, "Invalid data path");
    let parent = path.parent().ok_or_else(invalid_path)?;
    let name = path.file_name().ok_or_else(invalid_path)?;
    fs::create_dir_all(parent)?;

    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let (temporary, mut file) = loop {
        let mut filename = std::ffi::OsString::from(".");
        filename.push(name);
        let counter = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        filename.push(format!(".tmp-{}-{counter}", std::process::id()));
        let temporary = parent.join(filename);
        match options.open(&temporary) {
            Ok(file) => break (temporary, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };
    let written = (|| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        write(&mut file)?;
        file.sync_all()
    })();
    drop(file);
    let result = written.and_then(|()| publish(&temporary, path));
    let cleanup = match fs::remove_file(&temporary) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    };
    result.and(cleanup)
}
fn configure_python(app: &tauri::App) {
    if let Ok(root) = app.path().resource_dir() {
        if root.join("quotacore/__main__.py").is_file() { runtime::configure(root); return; }
    }
    // Source development only; release builds never use a compile-machine path.
    #[cfg(debug_assertions)]
    runtime::configure(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
}

fn emit_snapshot(app: &tauri::AppHandle) {
    static LAST: std::sync::Mutex<Option<snapshot_watch::Fingerprint>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let snapshot = read_snapshot();
    if !last.get_or_insert_with(Default::default).changed(&snapshot) { return; }
    #[cfg(windows)] update_taskbar_snapshot(snapshot.clone(), settings_window::current().privacy.hide_account);
    tray::update_snapshot(app, snapshot.as_ref());
    if std::env::var_os("AI_USAGE_SNAPSHOT_TRACE").is_some() {
        eprintln!("snapshot-emit {}", snapshot.as_ref().and_then(|s|s["generated_at"].as_str()).unwrap_or("none"));
    }
    let _ = app.emit("snapshot", SnapshotEvent { snapshot });
}
#[cfg(windows)]
fn update_taskbar_snapshot(snapshot: Option<Value>, hide_account: bool) {
    taskbar::update_snapshot(display_privacy::snapshot_for_display(snapshot, hide_account));
}

fn status_page(provider: &str) -> Option<&'static str> {
    match provider {
        "claude" | "anthropic_admin" => Some("https://status.claude.com"),
        "codex" | "openai_admin" => Some("https://status.openai.com"),
        "copilot" => Some("https://www.githubstatus.com"),
        _ => None,
    }
}

#[tauri::command]
async fn open_service_status(provider: String) -> Result<(), String> {
    let url = status_page(&provider).ok_or("Unknown provider status page")?;
    open_browser(url).await
}

fn project_page(page: &str) -> Option<&'static str> {
    match page {
        "home" => Some("https://github.com/Berkayr/ai-usage-widget"),
        "issues" => Some("https://github.com/Berkayr/ai-usage-widget/issues/new/choose"),
        _ => None,
    }
}

#[tauri::command]
async fn open_project_page(page: String) -> Result<(), String> {
    let url = project_page(&page).ok_or("Unknown project page")?;
    open_browser(url).await
}

async fn open_browser(url: &'static str) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        use std::process::Command;
        #[cfg(target_os = "linux")]
        let mut command = Command::new("xdg-open");
        #[cfg(target_os = "macos")]
        let mut command = Command::new("open");
        #[cfg(windows)]
        let mut command = {
            use std::os::windows::process::CommandExt;
            let mut command = Command::new("rundll32.exe");
            command.arg("url.dll,FileProtocolHandler").creation_flags(0x08000000);
            command
        };
        command.arg(url).status().ok().filter(|status| status.success())
            .map(|_| ()).ok_or_else(|| "Could not open the page in your browser".to_string())
    }).await.map_err(|_| "Browser opener unavailable".to_string())?
}

#[tauri::command]
fn snapshot_rendered(window: tauri::WebviewWindow, generated_at: String) {
    if std::env::var_os("AI_USAGE_SNAPSHOT_TRACE").is_some() {
        eprintln!("snapshot-rendered {} [{}]", generated_at.chars().filter(|c| !c.is_control()).take(64).collect::<String>(), window.label());
    }
}
#[tauri::command]
fn get_snapshot() -> Value { json!({"snapshot": read_snapshot()}) }
#[tauri::command]
async fn refresh_now(app: tauri::AppHandle) -> RefreshResult {
    let requested = Instant::now();
    tauri::async_runtime::spawn_blocking(move || {
        let snapshot = refresh(requested)?;
        emit_snapshot(&app);
        Ok(snapshot)
    }).await.map_err(|_| "Refresh worker unavailable".to_string())?
}
fn initial_settings() -> Settings {
    Settings { featured_provider: Some("first".into()), ..Settings::default() }
}
fn load_settings() -> Settings { fs::read(settings_path()).ok().map(|data| parse_settings(&data)).unwrap_or_else(initial_settings) }

/// A saved list: the entries that this version reads, beside their source, and the rest with the reason.
pub(crate) struct Entries<T> { readable: Vec<(Value, T)>, unreadable: Vec<(Value, String)> }
impl<T> Entries<T> {
    pub(crate) fn read(saved: &Value, mut parse: impl FnMut(&Value) -> Result<T, String>) -> Self {
        let mut entries = Self { readable: vec![], unreadable: vec![] };
        match saved {
            Value::Null => {}
            Value::Array(list) => for entry in list {
                match parse(entry) {
                    Ok(value) => entries.readable.push((entry.clone(), value)),
                    Err(reason) => entries.unreadable.push((entry.clone(), reason)),
                }
            },
            _ => entries.unreadable.push((saved.clone(), "expected a list".into())),
        }
        entries
    }
    pub(crate) fn values(self) -> Vec<T> { self.readable.into_iter().map(|(_, value)| value).collect() }
    fn error(&self) -> Option<String> {
        let reasons: Vec<_> = self.unreadable.iter().map(|(entry, reason)| {
            let name = ["name", "id"].iter().filter_map(|key| entry[*key].as_str()).find(|name| !name.is_empty()).unwrap_or("Unnamed");
            format!("{name} ({reason})")
        }).collect();
        (!reasons.is_empty()).then(|| reasons.join(", "))
    }
    fn into_sources(self) -> (Value, Vec<Value>) {
        (self.readable.into_iter().map(|(source, _)| source).collect(),
         self.unreadable.into_iter().map(|(source, _)| source).collect())
    }
}

struct Rejected { path: Vec<String>, saved: Value, reason: String }

fn parse_settings(data: &[u8]) -> Settings { read_settings(data).0 }

// Recover persisted fields independently; IPC deserialization remains strict.
fn read_settings(data: &[u8]) -> (Settings, Vec<Rejected>) {
    fn overlay(current: &mut Value, path: &mut Vec<String>, incoming: &Value, rejected: &mut Vec<Rejected>) {
        // These lists are read entry by entry instead.
        if matches!(path.as_slice(), [key] if matches!(key.as_str(), "widgets" | "userPalettes")) { return; }
        let slot = path.iter().try_fold(&*current, |slot, key| slot.get(key));
        if let (Value::Object(fields), None | Some(Value::Object(_))) = (incoming, slot) {
            for (key, value) in fields {
                let key = match (path.as_slice(), key.as_str()) {
                    ([parent], "xRatio") if parent == "placement" => "x_ratio",
                    ([parent], "yRatio") if parent == "placement" => "y_ratio",
                    _ => key,
                };
                path.push(key.to_owned());
                overlay(current, path, value, rejected);
                path.pop();
            }
            return;
        }
        let mut candidate = current.clone();
        // The defaults do not contain these keys, so there is no slot to fill yet.
        match path.as_slice() {
            [key] if key == "stripLayoutVersion" => candidate[key] = Value::Null,
            [parent, key] if parent == "providerColors" => candidate[parent][key] = Value::Null,
            _ => {}
        }
        let Some(slot) = slot_mut(&mut candidate, path) else { return; };
        *slot = incoming.clone();
        match serde_json::from_value::<Settings>(candidate.clone()) {
            Ok(_) => *current = candidate,
            Err(error) => rejected.push(Rejected { path: path.clone(), saved: incoming.clone(), reason: error.to_string() }),
        }
    }
    let raw = serde_json::from_slice::<Value>(data).ok().filter(Value::is_object);
    let mut rejected = vec![];
    let mut settings = serde_json::from_slice::<Settings>(data).unwrap_or_else(|_| {
        let mut value = serde_json::to_value(Settings::default()).expect("Settings serialize");
        if let Some(raw) = &raw { overlay(&mut value, &mut Vec::new(), raw, &mut rejected); }
        serde_json::from_value(value).unwrap_or_default()
    });
    settings.discard_unreadable.clear();
    let Some(raw) = raw else {
        if !data.is_empty() { settings.load_errors.insert("settings.json".into(), "not a JSON object".into()); }
        return (settings, rejected);
    };
    if let Ok(valid) = serde_json::from_value::<Settings>(json!({"limitVisibility": raw["limitVisibility"]})) {
        settings.limit_visibility = valid.limit_visibility;
    }
    for field in &rejected { settings.load_errors.insert(field.path.join("."), field.reason.clone()); }
    let (widgets, palettes) = (widgets::entries(&raw["widgets"]), user_palettes::entries(&raw["userPalettes"]));
    for (key, error) in [("widgets", widgets.error()), ("userPalettes", palettes.error())] {
        if let Some(error) = error { settings.load_errors.insert(key.into(), error); }
    }
    settings.widgets = widgets.values();
    settings.user_palettes = palettes.values();
    (settings, rejected)
}

fn slot_mut<'a>(value: &'a mut Value, path: &[String]) -> Option<&'a mut Value> {
    path.iter().try_fold(value, |slot, key| slot.as_object_mut()?.get_mut(key))
}

fn write_settings(path: PathBuf, settings: &Settings, saved: &[u8]) -> Result<(), String> {
    // Nothing of a damaged file can be merged, so it stays beside the new one.
    if !saved.is_empty() && !serde_json::from_slice::<Value>(saved).is_ok_and(|raw| raw.is_object()) {
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs();
        private_write(path.with_file_name(format!("settings.unreadable-{time}.json")), saved.to_vec())?;
    }
    private_write(path, encode_settings(settings, saved).map_err(|e| e.to_string())?)
}

fn encode_settings(settings: &Settings, saved: &[u8]) -> serde_json::Result<Vec<u8>> {
    let mut value = serde_json::to_value(settings)?;
    for key in ["loadErrors", "discardUnreadable"] { value.as_object_mut().expect("Settings object").remove(key); }
    if let Some(mut raw) = serde_json::from_slice::<Value>(saved).ok().filter(Value::is_object) {
        let (loaded, rejected) = read_settings(saved);
        let lists = [("widgets", widgets::entries(&raw["widgets"]).into_sources()),
                     ("userPalettes", user_palettes::entries(&raw["userPalettes"]).into_sources())];
        let mut kept = vec![];
        for (key, (readable, unreadable)) in lists {
            if unreadable.is_empty() { continue; }
            let source = std::mem::replace(&mut raw[key], readable);
            if !settings.discard_unreadable.iter().any(|name| name == key) { kept.push((key, source, unreadable)); }
        }
        let mut known = serde_json::to_value(loaded)?;
        preserve_unknown_settings(&raw, &known, &mut value, "");
        for Rejected { path, saved, .. } in rejected {
            // A value that the user has not changed is still only the default in its place.
            let (Some(current), Some(default)) = (slot_mut(&mut value, &path), slot_mut(&mut known, &path)) else { continue; };
            if current == default { *current = saved; }
        }
        for (key, source, unreadable) in kept {
            let list = value.as_object_mut().expect("Settings object").entry(key).or_insert_with(|| json!([]));
            match list.as_array_mut() {
                Some(entries) if source.is_array() || !entries.is_empty() => entries.extend(unreadable),
                _ => *list = source,
            }
        }
    }
    serde_json::to_vec_pretty(&value)
}

fn preserve_unknown_settings(raw: &Value, known: &Value, value: &mut Value, section: &str) {
    match (raw, known, value) {
        (Value::Object(raw), Value::Object(known), Value::Object(value)) => {
            for (key, saved) in raw {
                if let Some(field) = known.get(key) {
                    if let Some(current) = value.get_mut(key) {
                        preserve_unknown_settings(saved, field, current, key);
                    }
                } else if !(section == "placement" && matches!(key.as_str(), "xRatio" | "yRatio")
                    || section.is_empty() && matches!(key.as_str(), "widgets" | "stripLayoutVersion" | "paletteLoadError" | "loadErrors" | "discardUnreadable"))
                {
                    value.entry(key.clone()).or_insert_with(|| saved.clone());
                }
            }
        }
        (Value::Array(raw), Value::Array(known), Value::Array(value))
            if matches!(section, "widgets" | "userPalettes") =>
        {
            for current in value {
                let id = current["id"].clone();
                if let (Some(saved), Some(field)) = (raw.iter().find(|row| row["id"] == id),
                                                      known.iter().find(|row| row["id"] == id)) {
                    preserve_unknown_settings(saved, field, current, section);
                }
            }
        }
        _ => {}
    }
}

fn save_settings(app: tauri::AppHandle, mut settings: Settings) -> Result<(), String> {
    user_palettes::validate(&settings.user_palettes)?;
    settings.taskbar.color_mode=settings.color_mode.clone();
    settings.taskbar.dot_count=settings.dot_count;
    settings.tray.hide_widget &= settings.tray.enabled;
    let path = settings_path();
    let saved = fs::read(&path).unwrap_or_default();
    let check_service = settings.status_badge.enabled && !parse_settings(&saved).status_badge.enabled;
    write_settings(path, &settings, &saved)?;
    if check_service {
        let handle = app.clone();
        thread::spawn(move || {
            if refresh(Instant::now()).is_ok() { emit_snapshot(&handle); }
        });
    }
    settings_window::set_preview(&app, settings)?;
    widgets::sync(app);
    Ok(())
}

fn current_monitor(window: &tauri::WebviewWindow) -> Result<tauri::Monitor, String> {
    #[cfg(target_os = "linux")]
    if linux::wayland() { let options=settings_window::current_for(window.label()).linux; let monitors=window.available_monitors().map_err(|e|e.to_string())?; return options.monitor.as_ref().and_then(|selection| monitors.iter().enumerate().find(|(i,m)| selection.matches(*i as i32, m.name().map(String::as_str).unwrap_or(""))).map(|(_,m)|m.clone())).or_else(||window.primary_monitor().ok().flatten()).or_else(||monitors.into_iter().next()).ok_or_else(||"No monitor available".into()); }
    if let Some(monitor)=window.current_monitor().map_err(|e|e.to_string())? { return Ok(monitor); }
    let position = window.outer_position().map_err(|e| e.to_string())?;
    window.available_monitors().map_err(|e| e.to_string())?.into_iter().min_by_key(|monitor| { let area=monitor.work_area(); let cx=position.x+window.outer_size().map(|s|s.width as i32/2).unwrap_or(0); let cy=position.y+window.outer_size().map(|s|s.height as i32/2).unwrap_or(0); let x=(cx-(area.position.x+area.size.width as i32/2)).abs(); let y=(cy-(area.position.y+area.size.height as i32/2)).abs(); x.saturating_add(y) }).ok_or_else(||"No monitor available".into())
}
#[tauri::command]
fn get_monitor_scale(window: tauri::WebviewWindow) -> Result<f64, String> { window.scale_factor().map_err(|e|e.to_string()) }
// Only ever shrinks: re-sending the current height would overwrite a pending fit_window_height.
fn height_cap(current: u32, max_css_px: Option<f64>, factor: f64) -> Option<u32> {
    max_css_px.filter(|h|h.is_finite()).map(|h|(h.max(1.0)*factor).round() as u32).filter(|&h|current>h)
}
// X11 applies a resize later, so inner_size can still report the previous one.
// Last requested (width, height); a zero height means the user owns it.
static REQUESTED_SIZE: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, (u32,u32)>>> = std::sync::LazyLock::new(std::sync::Mutex::default);
#[tauri::command]
fn resize_widget(window: tauri::WebviewWindow, scale: f64, width_css_px: Option<f64>, max_height_css_px: Option<f64>, height_css_px: Option<f64>, onboarding: Option<bool>, corner_radius_css_px: Option<f64>) -> Result<(), String> {
    shape_region::set_onboarding(&window, onboarding.unwrap_or(false));
    let scale = normalize_scale(scale) / 100.0;
    // Even with content fitting off, a retained manual height must respect
    // the same fitted box used by the frontend and settings map.
    let factor = window.scale_factor().map_err(|e|e.to_string())?;
    #[cfg(target_os = "linux")]
    linux_blur::set_corner_radius(&window, corner_radius_css_px, factor);
    #[cfg(not(target_os = "linux"))]
    let _ = corner_radius_css_px;
    let fitted = height_css_px.filter(|h| h.is_finite()).map(|h| (h.max(1.0)*factor).round() as u32);
    #[cfg(target_os = "linux")]
    if linux::layered(window.label()) && fitted.is_some() {
        let width = width_css_px.unwrap_or(340.0 * scale).clamp(1.0, 10000.0).round() as i32;
        return linux::resize_layer(&window, Some(width), height_css_px);
    }
    let old = window.inner_size().map_err(|e|e.to_string())?;
    let requested_height = REQUESTED_SIZE.lock().map_err(|e|e.to_string())?.entry(window.label().into()).or_default().1;
    let current_height = if requested_height > 0 { requested_height } else { old.height };
    let cap = height_cap(current_height, max_height_css_px, factor);
    #[cfg(target_os = "linux")]
    if linux::layered(window.label()) { return linux::resize_layer(&window, Some((width_css_px.unwrap_or(340.0 * scale).clamp(1.0, 10000.0)).round() as i32), cap.map(|h| h as f64 / factor)); }
    let height = fitted.or(cap).unwrap_or(current_height);
    let width=(width_css_px.unwrap_or(340.0*scale).clamp(1.0,10000.0)*factor).round() as u32;
    let settings=settings_window::current_for(window.label()); placement::resize(&window, &settings, width, height)?;
    REQUESTED_SIZE.lock().map_err(|e|e.to_string())?.insert(window.label().into(), (width, if requested_height > 0 || fitted.is_some() || cap.is_some() { height } else { 0 }));
    Ok(())
}
#[tauri::command]
fn fit_window_height(window: tauri::WebviewWindow, height_css_px: f64) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if linux::layered(window.label()) { return linux::resize_layer(&window, None, Some(height_css_px)); }
    let factor=window.scale_factor().map_err(|e|e.to_string())?;
    // Shared placement caps the configured work area, including manual overrides.
    let height=(height_css_px.max(1.0)*factor).round() as u32;
    let old_size=window.inner_size().map_err(|e|e.to_string())?;
    let mut sizes=REQUESTED_SIZE.lock().map_err(|e|e.to_string())?;
    let requested=sizes.entry(window.label().into()).or_default();
    let current=if requested.1 > 0 { requested.1 } else { old_size.height };
    if (current as i64 - height as i64).abs() <= 1 { return Ok(()); }
    let width=if requested.0 > 0 { requested.0 } else { old_size.width };
    *requested=(width,height);
    drop(sizes);
    placement::resize(&window, &settings_window::current_for(window.label()), width, height)
}
#[tauri::command]
fn snap_window(window: tauri::WebviewWindow, corner: String) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if linux::layered(window.label()) { if corner=="Free" { return Err("Free positioning requires an X11 window; choose a corner on Wayland".into()); } let options=settings_window::current_for(window.label()).linux; let target=window.clone(); return window.run_on_main_thread(move ||linux::apply(&target,&options,&corner)).map_err(|e|e.to_string()); }
    if corner=="Free" { return Ok(()); }
    let monitor=current_monitor(&window)?; let area=monitor.work_area(); let size=window.outer_size().map_err(|e|e.to_string())?;
    let left=corner.ends_with("left"); let top=corner.starts_with("Top");
    #[cfg(target_os="linux")] let margin=(settings_window::current_for(window.label()).linux.margin.clamp(0,64) as f64 * monitor.scale_factor()).round() as i32;
    #[cfg(not(target_os="linux"))] let margin=0;

    let x=if left {area.position.x+margin} else {area.position.x+area.size.width as i32-size.width as i32-margin};
    let y=if top {area.position.y+margin} else {area.position.y+area.size.height as i32-size.height as i32-margin};
    window.set_position(tauri::PhysicalPosition::new(x,y)).map_err(|e|e.to_string())
}
#[tauri::command]
fn save_window_state(window: tauri::WebviewWindow) -> Result<(), String> {
    if settings_window::is_previewing() { return Ok(()); }
    // Layer geometry belongs to the compositor and settings, not window.json.
    #[cfg(target_os = "linux")]
    if linux::layered(window.label()) { return Ok(()); }
    let position = window.outer_position().map_err(|e| e.to_string())?; let size = window.outer_size().map_err(|e| e.to_string())?;
    let path = window_path(window.label())?; fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    private_write(path, serde_json::to_vec(&json!({"x":position.x,"y":position.y,"width":size.width,"height":size.height})).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}
fn restore_window(window: &tauri::WebviewWindow) {
    if let Ok(value) = window_path(window.label()).map_err(std::io::Error::other).and_then(fs::read).and_then(|data| serde_json::from_slice::<Value>(&data).map_err(std::io::Error::other)) {
        if let (true,Some(x),Some(y))=(window.label()==widgets::MAIN_ID,value["x"].as_i64(),value["y"].as_i64()) { let _=window.set_position(tauri::PhysicalPosition::new(x as i32,y as i32)); }
        if let (Some(w),Some(h))=(value["width"].as_u64(),value["height"].as_u64()) { let _=window.set_size(tauri::PhysicalSize::new(w as u32,h as u32)); }
    } else if let Some(monitor)= (window.label()==widgets::MAIN_ID).then(|| window.primary_monitor().ok().flatten()).flatten() {
        let size=monitor.size(); let position=monitor.position(); let width=340_u32.min(size.width);
        let _=window.set_size(tauri::PhysicalSize::new(width,size.height));
        let _=window.set_position(tauri::PhysicalPosition::new(position.x+size.width as i32-width as i32,position.y));
    }
}
fn clear_widget_state(label: &str) {
    REQUESTED_SIZE.lock().unwrap_or_else(|e| e.into_inner()).remove(label);
    shape_region::reset(label);
    settings_window::clear_preview(label);
    #[cfg(target_os = "linux")]
    {
        linux::clear_widget_state(label);
        linux_blur::clear_widget_state(label);
    }
}

fn initialize_widget(window: &tauri::WebviewWindow) -> Result<(), String> {
    let main = window.label() == widgets::MAIN_ID;
    let settings = settings_window::current_for(window.label());
    #[cfg(not(target_os="linux"))] restore_window(window);
    #[cfg(target_os="linux")] {
        let mut options = settings.linux.clone();
        if !main { options.monitor = settings.placement.monitor.clone().map(linux::MonitorSelection::Name); }
        linux::initialize(window, &options, &settings.position);
        if !linux::layered(window.label()) { restore_window(window); }
        if main {
            if !linux::wayland() { let _ = snap_window(window.clone(), settings.position.clone()); }
        }
    }
    #[cfg(not(target_os="linux"))] if main && !tray::widget_hidden() { window.show().map_err(|e| e.to_string())?; }
    #[cfg(windows)] window_effects::apply(window, &settings.theme)?;
    if !main { placement::apply(window, &settings)?; }
    shape_region::request(window);
    let target = window.clone();
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Resized(_) | tauri::WindowEvent::ScaleFactorChanged { .. }) {
            shape_region::request(&target);
        }
        if matches!(event, tauri::WindowEvent::ScaleFactorChanged { .. } | tauri::WindowEvent::Moved(_)) {
            if let Ok(factor) = target.scale_factor() { let _ = target.emit_to(target.label(), "monitor-scale", factor); }
        }
        if matches!(event, tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_)) {
            let _ = save_window_state(target.clone());
        }
        #[cfg(target_os="linux")]
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            if !main && linux::layered(target.label()) {
                api.prevent_close();
                linux::mark_layer_closed(target.label());
                let _ = target.hide();
                placement::monitor_changed(target.app_handle().clone());
            }
        }
    });
    Ok(())
}

fn start_background(app: tauri::AppHandle) {
    let path = snapshot_path();
    if let Some(parent) = path.parent() { let _ = fs::create_dir_all(parent); }
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let watcher = path.parent().and_then(|parent| {
        #[cfg(debug_assertions)]
        if std::env::var_os("AI_USAGE_SOAK_NO_WATCHER").is_some() { eprintln!("snapshot-watcher-disabled"); return None; }
        let target = path.clone();
        let mut watcher = notify::recommended_watcher(move |event: Result<notify::Event,notify::Error>| {
            if event.as_ref().map(|e| snapshot_watch::relevant(e, &target)).unwrap_or(false) {
                let _ = sender.try_send(());
            }
        }).ok()?;
        watcher.watch(parent, RecursiveMode::NonRecursive).ok()?;
        Some(watcher)
    });
    let reader = app.clone();
    thread::spawn(move || {
        let _watcher = watcher;
        emit_snapshot(&reader);
        loop {
            match receiver.recv_timeout(Duration::from_secs(300)) {
                Ok(()) => {
                    // Fixed coalescing window bounds latency even under continuous writes.
                    thread::sleep(Duration::from_millis(400));
                    while receiver.try_recv().is_ok() {}
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => thread::sleep(Duration::from_secs(300)),
                Err(_) => (),
            }
            emit_snapshot(&reader);
        }
    });
    thread::spawn(move || loop {
        if let Err(error) = refresh(Instant::now()) { let _ = app.emit("refresh-error", error); }
        emit_snapshot(&app);
        thread::sleep(Duration::from_secs(300));
    });
}
#[tauri::command]
fn get_linux_hint(window: tauri::WebviewWindow) -> Option<&'static str> { #[cfg(target_os="linux")] { return linux::placement_hint(window.label()); } #[cfg(not(target_os="linux"))] { None } }
#[tauri::command]
fn set_autostart(enabled: bool) -> Result<(),String> {
    #[cfg(target_os="linux")] { linux::set_autostart(enabled) }
    #[cfg(windows)] { autostart::set(enabled) }
    #[cfg(not(any(target_os="linux", windows)))] { let _=enabled; Err("Start at login is unavailable on this platform".into()) }
}
#[tauri::command]
fn get_autostart() -> Result<bool,String> {
    #[cfg(target_os="linux")] { linux::get_autostart() }
    #[cfg(windows)] { autostart::get() }
    #[cfg(not(any(target_os="linux", windows)))] { Err("Start at login is unavailable on this platform".into()) }
}
#[tauri::command]
async fn get_desktop_info(window: tauri::WebviewWindow, widget_id: Option<String>) -> Result<Value,String> {
    let window=widgets::command_window(window, widget_id.as_deref())?;
    #[cfg(target_os="linux")] {
        let (sender, receiver) = std::sync::mpsc::channel();
        let label=window.label().to_owned();
        window.run_on_main_thread(move || { let _ = sender.send(linux::desktop_info(&label)); }).map_err(|e|e.to_string())?;
        receiver.recv().map_err(|e|e.to_string())
    }
    #[cfg(not(target_os="linux"))] { let _=window; Ok(json!({"platform": std::env::consts::OS, "layerShell": false, "monitors": []})) }
}
#[tauri::command]
fn set_linux_focus(window: tauri::WebviewWindow, open: bool, focus: Option<bool>) {
    #[cfg(target_os="linux")] {
        linux::set_linux_focus(window.clone(), open);
        if open && focus == Some(true) { let _ = window.set_focus(); }
    }
    #[cfg(not(target_os="linux"))]
    let _ = (window, open, focus);
}
pub fn run() {
    #[cfg(target_os = "linux")]
    {
        native_widget::open_if_chosen();
        host_webkit::select();
    }
    normalize_state_override();
    // Held until the process ends.
    #[cfg(target_os = "linux")]
    let _window = match quotacore::paths::claim_window() {
        Ok(Some(claim)) => Some(claim),
        Ok(None) => return eprintln!("AI Usage is already open"),
        Err(error) => {
            eprintln!("AI Usage: could not check for another window: {error}");
            None
        }
    };
    #[cfg(target_os = "linux")]
    native::prepare();
    tauri::Builder::default().invoke_handler(tauri::generate_handler![snapshot_rendered,open_service_status,open_project_page,get_quote,get_queue,get_runtime_diagnostics,notifications::get_webhook_status,notifications::save_webhook_url,notifications::send_test_notification,get_snapshot,refresh_now,get_provider_config,configure_providers,set_local_history,export_history,set_reset_grants,widgets::load_settings,widgets::save_settings,save_window_state,get_monitor_scale,fit_window_height,resize_widget,snap_window,set_autostart,get_autostart,get_desktop_info,set_linux_focus,get_linux_hint,settings_window::open_settings,settings_window::finish_settings,settings_window::settings_open,settings_window::save_history_panel,settings_window::preview_settings,tray::get_tray_settings,tray::resize_popup,tray::close_popup,tray::show_widget,placement::get_placement_monitors,placement::capture_position]).on_page_load(|webview,payload| { #[cfg(target_os="linux")] if widgets::id_from_label(webview.label()).is_ok() && payload.event()==tauri::webview::PageLoadEvent::Finished { let _=webview.eval(linux::SCRIPT); } }).setup(|app| { migration::run(); configure_python(app); settings_window::initialize(); let window=widgets::build(app.handle(), widgets::MAIN_ID)?; initialize_widget(&window)?; widgets::sync(app.handle().clone()); placement::watch(app.handle().clone()); tray::start(app.handle()); #[cfg(debug_assertions)] settings_window::start_soak(app.handle().clone()); #[cfg(windows)] taskbar::start(app.handle().clone()); start_background(app.handle().clone()); Ok(()) }).run(tauri::generate_context!()).expect("error while running AI Usage");
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    #[test]
    fn state_override_is_absolute_and_ignores_an_empty_value() {
        use std::ffi::OsStr;
        let current = std::env::current_dir().unwrap();
        assert_eq!(state_override(OsStr::new("")), None);
        assert_eq!(state_override(OsStr::new("state/quota")), Some(current.join("state/quota")));
        assert_eq!(state_override(OsStr::new("~/quota")), dirs::home_dir().map(|home| home.join("quota")));
        assert_eq!(state_override(current.as_os_str()), Some(current));
    }

    #[test]
    fn collector_worker_runs_off_the_calling_thread() {
        tauri::async_runtime::block_on(async {
            let caller = thread::current().id();
            let result = run_collector_worker("worker unavailable", move || {
                assert_ne!(thread::current().id(), caller);
                Ok(json!({"initialized": true}))
            })
            .await;
            assert_eq!(result, Ok(json!({"initialized": true})));
        });
    }

    #[test]
    fn collector_worker_distinguishes_operation_and_join_errors() {
        tauri::async_runtime::block_on(async {
            let error = run_collector_worker("worker unavailable", || Err("collector timed out".into())).await;
            assert_eq!(error, Err("collector timed out".into()));

            let error = run_collector_worker("worker unavailable", || panic!("synthetic worker panic")).await;
            assert_eq!(error, Err("worker unavailable".into()));
        });
    }

    pub(super) struct WriteTestDir(pub(super) PathBuf);

    impl WriteTestDir {
        pub(super) fn new(case: &str) -> Self {
            let root = std::env::temp_dir().join(format!("ai-usage-private-write-{case}-{}", std::process::id()));
            fs::create_dir(&root).unwrap();
            Self(root)
        }
    }

    impl Drop for WriteTestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn private_write_replaces_existing_file_without_temp_leftovers() {
        let root = WriteTestDir::new("replace");
        let target = root.0.join("settings.json");
        let previous = root.0.join("previous.json");
        fs::write(&target, b"old settings").unwrap();
        fs::hard_link(&target, &previous).unwrap();

        private_write(target.clone(), b"new settings".to_vec()).unwrap();

        assert_eq!(fs::read(&target).unwrap(), b"new settings");
        assert_eq!(fs::read(previous).unwrap(), b"old settings");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 2);
    }

    #[test]
    fn private_write_preserves_existing_data_on_failure() {
        let root = WriteTestDir::new("rename-failure");
        let target = root.0.join("window.json");
        fs::create_dir(&target).unwrap();
        let existing = target.join("existing.json");
        fs::write(&existing, b"old data").unwrap();

        assert!(private_write(target, b"new data".to_vec()).is_err());

        assert_eq!(fs::read(&existing).unwrap(), b"old data");
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let parent = existing.parent().unwrap();
            let permissions = fs::metadata(parent).unwrap().permissions();
            fs::set_permissions(parent, fs::Permissions::from_mode(0o500)).unwrap();
            let probe = parent.join("write-probe");
            let probe_result = fs::write(&probe, b"");
            let result = match &probe_result {
                Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                    Some(private_write(existing.clone(), b"new data".to_vec()))
                }
                _ => None,
            };
            fs::set_permissions(parent, permissions).unwrap();
            // Privileged runners can write to the directory despite its mode.
            if probe_result.is_ok() {
                fs::remove_file(probe).unwrap();
            }
            if let Some(result) = result {
                assert!(result.is_err());
            }
            assert_eq!(fs::read(&existing).unwrap(), b"old data");
            assert_eq!(fs::read_dir(parent).unwrap().count(), 1);
        }
    }

    #[test]
    fn expand_home_resolves_only_the_current_users_tilde() {
        let home = dirs::home_dir().expect("test requires a home directory");
        assert_eq!(expand_home(Path::new("~/x")), home.join("x"));
        assert_eq!(expand_home(Path::new("~")), home);
        for path in ["/abs", "rel", "~someone/x"] {
            assert_eq!(expand_home(Path::new(path)), Path::new(path));
        }
    }

    #[test]
    fn refresh_only_reuses_a_run_started_after_the_request() {
        let started = Instant::now();
        let last = Mutex::new(Some((started, Ok(Some(json!({"run":1}))))));
        let earlier = started - Duration::from_secs(1);
        assert_eq!(refresh_with(&last, earlier, || panic!("Started a redundant collector")), Ok(Some(json!({"run":1}))));
        for requested in [started, started + Duration::from_secs(1)] {
            *last.lock().unwrap() = Some((started, Ok(Some(json!({"run":1})))));
            assert_eq!(refresh_with(&last, requested, || Ok(Some(json!({"run":2})))), Ok(Some(json!({"run":2}))));
        }
    }

    #[test]
    fn refresh_recovers_after_collector_panics() {
        let last = Mutex::new(None);
        let requested = Instant::now();
        assert!(std::panic::catch_unwind(|| refresh_with(&last, requested, || panic!("Synthetic collector panic"))).is_err());
        assert_eq!(refresh_with(&last, requested, || Ok(None)), Ok(None));
    }

    #[test]
    fn saving_known_settings_preserves_future_keys_in_the_saved_file() {
        let saved = br#"{
            "futureRoot": {"kind":"test"},
            "theme":"terminal",
            "limitVisibility":{"claude/main":true},
            "notifications":{"enabled":true,"futureOption":"retained","webhook":{"futureChannel":7}},
            "widgets":[{"id":"test","name":"Secondary","placement":{"monitor":"Test screen"},
                        "overrides":{"theme":"terminal","futureOverride":{"value":true}}}]
        }"#;
        let mut settings = parse_settings(saved);
        settings.theme = "system".into();
        settings.limit_visibility.clear();
        settings.widgets[0].overrides.remove("theme");
        let value: Value = serde_json::from_slice(&encode_settings(&settings, saved).unwrap()).unwrap();
        assert_eq!(value["theme"], "system");
        assert_eq!(value["futureRoot"]["kind"], "test");
        assert_eq!(value["notifications"]["enabled"], true);
        assert_eq!(value["notifications"]["futureOption"], "retained");
        assert_eq!(value["notifications"]["webhook"]["futureChannel"], 7);
        assert_eq!(value["limitVisibility"], json!({}));
        assert_eq!(value["widgets"][0]["overrides"], json!({"futureOverride":{"value":true}}));
    }

    #[test]
    fn history_settings_round_trip() {
        assert_eq!(Settings::default().history.history_mode, "card");
        assert!(!Settings::default().history.history_panel_open);
        assert_eq!(Settings::default().history.history_panel_layout, "stacked");
        let value = serde_json::json!({"historyEnabled":false,"historyMode":"panel",
            "historyCost":false,"historyModels":false,"historyHeatmap":false,
            "historyMachines":true,"historyPanelOpen":true,"historyPanelLayout":"single"});
        let settings: Settings = serde_json::from_value(value.clone()).unwrap();
        let written = serde_json::to_value(settings).unwrap();
        for (key, expected) in value.as_object().unwrap() {
            assert_eq!(&written[key], expected, "{key}");
        }
    }
    #[cfg(debug_assertions)]
    #[test]
    fn debug_config_override_is_isolated_from_known_folders() {
        let key = "AI_USAGE_TEST_CONFIG_HOME";
        let previous = std::env::var_os(key);
        let root = std::env::temp_dir().join("fictional-acceptance-config");
        std::env::set_var(key, &root);
        let actual = settings_path();
        if let Some(value) = previous { std::env::set_var(key, value); }
        else { std::env::remove_var(key); }
        assert_eq!(actual, root.join("ai-usage/settings.json"));
    }

    #[test]
    fn full_settings_json_preserves_every_key_and_value() {
        let mut fixture: serde_json::Value = serde_json::from_str(include_str!("../../../docs/tools/fixtures/full-settings.json")).unwrap();
        fixture.as_object_mut().unwrap().extend(serde_json::to_value(HistorySettings::default()).unwrap().as_object().unwrap().clone());
        let settings: Settings = serde_json::from_value(fixture.clone()).unwrap();
        let output = serde_json::to_value(settings).unwrap();
        let placement = fixture["placement"].as_object_mut().unwrap();
        let x = placement.remove("xRatio").unwrap();
        let y = placement.remove("yRatio").unwrap();
        placement.insert("x_ratio".into(), x);
        placement.insert("y_ratio".into(), y);
        assert_eq!(output, fixture);
    }
    #[test]
    fn legacy_settings_default_service_and_privacy_off() {
        let legacy = parse_settings(br#"{"theme":"system"}"#);
        assert!(!legacy.status_badge.enabled);
        assert!(!legacy.privacy.hide_account);
        let explicit = parse_settings(br#"{"status_badge":{"enabled":true},"privacy":{"hide_account":true}}"#);
        assert!(explicit.status_badge.enabled);
        assert!(explicit.privacy.hide_account);
        assert_eq!(status_page("claude"), Some("https://status.claude.com"));
        assert_eq!(status_page("https://example.invalid"), None);
    }

    #[test]
    fn project_pages_accept_only_known_destinations() {
        assert_eq!(project_page("home"), Some("https://github.com/Berkayr/ai-usage-widget"));
        assert_eq!(project_page("issues"), Some("https://github.com/Berkayr/ai-usage-widget/issues/new/choose"));
        assert_eq!(project_page("https://example.invalid"), None);
    }

    #[test]
    fn legacy_settings_default_forecast_controls() {
        let legacy = parse_settings(b"{}");
        assert!(legacy.show_forecast);
        assert!(legacy.show_pace_marker);
        assert!(!legacy.show_pace_delta);
        assert!(!legacy.local_reset_time);
        assert!(legacy.native_collector);
    }

    #[test]
    fn legacy_settings_default_notification_switches_off() {
        let legacy = serde_json::to_value(parse_settings(b"{}")).unwrap();
        let options = &legacy["notifications"];
        for key in ["enabled", "threshold", "forecast", "reset", "use_or_lose"] {
            assert_eq!(options[key], false);
        }
        assert_eq!(options["thresholds"], json!([70, 90, 100]));
        assert_eq!(options["forecast_lead_minutes"], 30);
        assert_eq!(options["webhook"], json!({"enabled":false,"format":"json"}));
    }

    #[test]
    fn quote_position_defaults_and_round_trips() {
        let old: Settings = serde_json::from_value(json!({"quoteEnabled":true})).unwrap();
        assert_eq!(old.quote_position,"bottom");
        let top: Settings = serde_json::from_value(json!({"quotePosition":"top"})).unwrap();
        assert_eq!(serde_json::to_value(top).unwrap()["quotePosition"],"top");
    }
    #[test]
    fn quote_disabled_never_starts_collector() {
        for settings in [
            Settings::default(),
            Settings { quote_enabled: true, shape: Shape::Pill, ..Settings::default() },
            Settings { quote_enabled: true, shape: Shape::Strip, ..Settings::default() },
        ] {
            let result = quote_if_enabled(settings, |_, _| panic!("Disabled quote started collector/network"));
            assert_eq!(result.unwrap()["status"], "disabled");
        }
    }
    #[test]
    fn provider_layout_migration_and_round_trip() {
        assert_eq!(initial_settings().featured_provider.as_deref(), Some("first"));
        for choice in ["first", "auto", "none", "unknown"] {
            let data = serde_json::to_vec(&json!({"featuredProvider":choice})).unwrap();
            let restored = parse_settings(&data);
            assert_eq!(restored.featured_provider.as_deref(), Some(choice));
            let saved = serde_json::to_vec(&restored).unwrap();
            assert_eq!(parse_settings(&saved).featured_provider.as_deref(), Some(choice));
        }
        let legacy = parse_settings(b"{}");
        assert!(legacy.featured_provider.is_none());
        assert!(legacy.provider_order.is_empty());
        assert!(!legacy.reactor_motion);
        let value = br#"{"providerOrder":["gemini","claude"],"hiddenProviders":["codex"],"featuredProvider":"claude","featuredPosition":"top","reactorMotion":true}"#;
        let settings = parse_settings(value);
        let restored = parse_settings(&serde_json::to_vec(&settings).unwrap());
        assert_eq!(restored.provider_order, vec!["gemini", "claude"]);
        assert_eq!(restored.hidden_providers, vec!["codex"]);
        assert_eq!(restored.featured_provider.as_deref(), Some("claude"));
        assert_eq!(restored.featured_position.as_deref(), Some("top"));
        assert!(restored.reactor_motion);
    }
    #[test]
    fn provider_colors_migrate_and_round_trip() {
        assert!(parse_settings(b"{}").provider_colors.is_empty());
        let settings = parse_settings(br##"{"providerColors":{"claude":"#b85d40","codex":"#00745c"}}"##);
        assert_eq!(settings.provider_colors.get("claude").unwrap(), "#b85d40");
        let data = serde_json::to_vec(&settings).unwrap();
        assert_eq!(parse_settings(&data).provider_colors, settings.provider_colors);
    }
    #[test]
    fn limit_visibility_and_separate_pools_round_trip() {
        let legacy = parse_settings(b"{}");
        assert!(legacy.limit_visibility.is_empty());
        assert!(!legacy.separate_pools);
        let oversized = "k".repeat(129);
        let settings: Settings = serde_json::from_value(json!({
            "separatePools": true,
            "limitVisibility": {
                "gemini/claude-and-gpt-models": true,
                "gemini/main": false,
                "non-bool-str": "show",
                "non-bool-num": 1,
                "non-bool-null": null,
                "": true,
                oversized: true
            }
        })).unwrap();
        assert!(settings.separate_pools);
        assert_eq!(settings.limit_visibility.len(), 2);
        assert_eq!(settings.limit_visibility.get("gemini/claude-and-gpt-models"), Some(&true));
        assert_eq!(settings.limit_visibility.get("gemini/main"), Some(&false));
        let encoded = serde_json::to_vec(&settings).unwrap();
        let restored = parse_settings(&encoded);
        assert_eq!(restored.separate_pools, true);
        assert_eq!(restored.limit_visibility, settings.limit_visibility);
    }


    #[test]
    fn shape_schema_migrates_and_preserves_supported_values() {
        assert!(parse_settings(b"{}").shape == Shape::Portrait);
        for value in ["portrait", "landscape", "square", "circle", "pill", "strip"] {
            let input = serde_json::to_vec(&json!({"shape":value})).unwrap();
            let settings = parse_settings(&input);
            assert_eq!(serde_json::to_value(settings).unwrap()["shape"], value);
        }
        assert!(parse_settings(br#"{"shape":"unknown"}"#).shape == Shape::Portrait);
        let migrated = parse_settings(br#"{"theme":"compact-strip","shape":"portrait","stripLayoutVersion":1}"#);
        let saved = serde_json::to_value(migrated).unwrap();
        assert_eq!(saved["stripLayoutVersion"], 1);
        assert_eq!(saved["shape"], "portrait");
    }
    #[test]
    #[cfg(target_os = "linux")]
    fn partial_settings_preserve_explicit_monitor() {
        let settings: Settings = serde_json::from_str(
            r#"{"linux":{"monitor":"HDMI-A-1"},"scale":150}"#,
        ).unwrap();
        assert!(settings.linux.monitor.as_ref().unwrap().matches(1, "HDMI-A-1"));
        assert_eq!(settings.scale, 150.0);
        assert_eq!(settings.palette, Settings::default().palette);
        assert_eq!(settings.widget_opacity, 100);
        assert_eq!(settings.background_opacity, 100);
        assert_eq!(settings.position, "Top right");
        assert_eq!(settings.theme, "system");
        assert_eq!(settings.color_mode, "calm");
        assert_eq!(settings.dot_count, 20);
        assert!(settings.lock_position);
        let settings: Settings = serde_json::from_str(r#"{"linux":{"monitor":2},"widgetOpacity":75}"#).unwrap();
        assert!(settings.linux.monitor.as_ref().unwrap().matches(2, "DP-2"));
        assert_eq!(settings.widget_opacity, 75);
        // Invalid explicit values must still be rejected.
        assert!(serde_json::from_str::<Settings>(r#"{"widgetOpacity":"invalid"}"#).is_err());
    }
}

#[cfg(test)]
mod settings_recovery_tests {
    use super::*;
    #[test]
    fn height_cap_only_shrinks() {
        assert_eq!(height_cap(640,Some(846.0),1.0),None);
        assert_eq!(height_cap(846,Some(340.0),1.0),Some(340));
        assert_eq!(height_cap(846,Some(f64::NAN),1.0),None);
    }
    #[test]
    fn fractional_scale_round_trip_and_recovery() {
        for scale in [102.5, 61.5, 82.0] {
            let value = json!({"scale":scale});
            let settings: Settings = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(settings.scale, scale);
            let data = serde_json::to_vec(&settings).unwrap();
            assert_eq!(parse_settings(&data).scale, scale);
            let mut damaged = value;
            damaged["theme"] = json!(false);
            assert_eq!(parse_settings(&serde_json::to_vec(&damaged).unwrap()).scale, scale);
        }
        assert_eq!(serde_json::from_str::<Settings>(r#"{"scale":82}"#).unwrap().scale, 82.0);
    }

    #[test]
    fn scale_limits_and_non_finite_values() {
        for (input, expected) in [(0.0,10.0), (375.0,300.0), (f64::NAN,100.0), (f64::INFINITY,100.0), (f64::NEG_INFINITY,100.0)] {
            assert_eq!(normalize_scale(input), expected);
        }
        for (value, expected) in [(json!(0),10.0), (json!(375),300.0), (Value::Null,100.0)] {
            let settings: Settings = serde_json::from_value(json!({"scale":value})).unwrap();
            assert_eq!(settings.scale, expected);
        }
        assert!(serde_json::from_str::<Settings>(r#"{"scale":"invalid"}"#).is_err());
    }

    #[test]
    fn frontend_scale_matrix_deserializes_without_loss() {
        let rows: Vec<Value> = serde_json::from_str(include_str!("../../../docs/tools/fixtures/scale-settings.json")).unwrap();
        assert_eq!(rows.len(), 30);
        for row in rows {
            let settings: Settings = serde_json::from_value(row.clone()).unwrap();
            assert_eq!(settings.scale, row["scale"].as_f64().unwrap());
            assert_eq!(settings.fine_tune, row["fineTune"].as_f64());
            assert_eq!(settings.size_preset.as_deref(), row["sizePreset"].as_str());
            assert_eq!(parse_settings(&serde_json::to_vec(&settings).unwrap()).scale, settings.scale);
        }
    }

    #[test]
    fn legacy_complete_file_preserves_values_without_theme() {
        let mut old = serde_json::to_value(Settings::default()).unwrap();
        for key in ["theme", "colorMode", "dotCount", "accentEdge"] { old.as_object_mut().unwrap().remove(key); }
        old["scale"] = json!(150); old["position"] = json!("Free");
        old["placement"]["y_ratio"] = json!(1.0); old["widgetOpacity"] = json!(75);
        #[cfg(target_os="linux")] { old["linux"]["monitor"] = json!("HDMI-A-1"); }
        let settings = parse_settings(&serde_json::to_vec(&old).unwrap());
        assert_eq!(settings.scale,150.0); assert_eq!(settings.position,"Free");
        assert_eq!(settings.placement.y_ratio,1.0); assert_eq!(settings.widget_opacity,75);
        assert_eq!(settings.theme,"system");
        #[cfg(target_os="linux")] assert!(settings.linux.monitor.unwrap().matches(0,"HDMI-A-1"));
    }
    #[test]
    fn invalid_fields_do_not_discard_valid_siblings() {
        let settings = parse_settings(br#"{"scale":150,"theme":false,"widgetOpacity":"bad","unknown":42,"placement":{"yRatio":1.0,"x_ratio":"bad"},"linux":{"monitor":"HDMI-A-1","margin":"bad"},"taskbar":{"enabled":true,"dotCount":"bad"}}"#);
        assert_eq!(settings.scale,150.0); assert_eq!(settings.theme,"system");
        assert_eq!(settings.widget_opacity,100); assert_eq!(settings.placement.y_ratio,1.0);
        assert_eq!(settings.placement.x_ratio,1.0); assert!(settings.taskbar.enabled);
        assert_eq!(settings.taskbar.dot_count,20);
        #[cfg(target_os="linux")] { assert!(settings.linux.monitor.unwrap().matches(0,"HDMI-A-1")); assert_eq!(settings.linux.margin,12); }
        assert_eq!(parse_settings(b"broken").scale,100.0);
    }
    #[test]
    fn invalid_field_keeps_provider_colors_and_strip_migration() {
        let settings = parse_settings(br##"{"widgetOpacity":"bad","theme":"compact-strip","shape":"portrait","stripLayoutVersion":1,"providerColors":{"claude":"#b85d40","codex":7}}"##);
        assert_eq!(settings.provider_colors.get("claude").map(String::as_str), Some("#b85d40"));
        assert_eq!(settings.provider_colors.len(), 1);
        assert_eq!(settings.strip_layout_version, 1);
    }
    #[test]
    fn saving_keeps_palettes_that_could_not_be_loaded() {
        let saved = br#"{"theme":"terminal","userPalettes":[{"id":"user-x","name":"x"}]}"#;
        let mut settings = parse_settings(saved);
        assert!(settings.load_errors.contains_key("userPalettes"));
        settings.theme = "system".into();
        let value: Value = serde_json::from_slice(&encode_settings(&settings, saved).unwrap()).unwrap();
        assert_eq!(value["theme"], "system");
        assert_eq!(value["userPalettes"], json!([{"id":"user-x","name":"x"}]));
    }

    fn palette(id: &str) -> Value {
        let colors: serde_json::Map<_, _> = ["bgWidget", "bgCard", "bgTrackOff", "textPrimary", "textSecondary", "textMuted", "border", "accent",
            "severityNormal", "severityWarning", "severityDanger"].map(|key| (key.to_owned(), json!("#abc"))).into_iter().collect();
        json!({"id":id,"name":id,"dark":colors,"light":colors})
    }
    // Loads `saved`, lets the settings window change it, and returns what a save writes.
    fn saved_after(saved: &Value, change: impl FnOnce(&mut Value)) -> Value {
        let saved = serde_json::to_vec(saved).unwrap();
        let mut shown = serde_json::to_value(parse_settings(&saved)).unwrap();
        change(&mut shown);
        let settings: Settings = serde_json::from_value(shown).unwrap();
        serde_json::from_slice(&encode_settings(&settings, &saved).unwrap()).unwrap()
    }

    #[test]
    fn adding_a_palette_keeps_the_unreadable_ones_until_they_are_deleted() {
        let mut newer = palette("user-newer");
        newer["dark"]["accent"] = json!({"p3": [0.1, 0.2, 0.3]});
        let duplicate = palette("user-good");
        let saved = json!({"userPalettes": [newer, palette("user-good"), 7, duplicate]});
        let shown = serde_json::to_value(parse_settings(&serde_json::to_vec(&saved).unwrap())).unwrap();
        assert_eq!(shown["userPalettes"], json!([palette("user-good")]));
        let error = shown["loadErrors"]["userPalettes"].as_str().unwrap();
        assert!(error.contains("user-newer (Missing palette color accent)"), "{error}");

        let added = saved_after(&saved, |shown| shown["userPalettes"].as_array_mut().unwrap().push(palette("user-new")));
        assert_eq!(added["userPalettes"], json!([palette("user-good"), palette("user-new"), newer, 7, duplicate]));
        assert!(added.get("loadErrors").is_none());

        let removed = saved_after(&saved, |shown| shown["userPalettes"] = json!([]));
        assert_eq!(removed["userPalettes"], json!([newer, 7, duplicate]));

        let deleted = saved_after(&saved, |shown| shown["discardUnreadable"] = json!(["userPalettes"]));
        assert_eq!(deleted["userPalettes"], json!([palette("user-good")]));
        assert!(deleted.get("discardUnreadable").is_none());
    }

    #[test]
    fn a_palette_collection_of_another_shape_survives_a_new_palette() {
        let saved = json!({"userPalettes": {"user-newer": palette("user-newer")}});
        assert_eq!(saved_after(&saved, |shown| shown["theme"] = json!("terminal"))["userPalettes"], saved["userPalettes"]);
        let added = saved_after(&saved, |shown| shown["userPalettes"] = json!([palette("user-new")]));
        assert_eq!(added["userPalettes"], json!([palette("user-new"), saved["userPalettes"]]));
    }

    #[test]
    fn saving_keeps_widgets_that_could_not_be_loaded_until_they_are_deleted() {
        let widget = |id: &str| json!({"id":id,"name":id,"placement":{"monitor":"Synthetic"},"overrides":{}});
        let mut newer = widget("newer");
        newer["overrides"]["shape"] = json!("hexagon");
        let saved = json!({"widgets": [newer, widget("side")]});
        let shown = serde_json::to_value(parse_settings(&serde_json::to_vec(&saved).unwrap())).unwrap();
        assert_eq!(shown["widgets"].as_array().unwrap().len(), 1);
        assert_eq!(shown["loadErrors"]["widgets"], "newer (invalid widget overrides)");

        let kept = saved_after(&saved, |shown| shown["theme"] = json!("terminal"));
        assert_eq!(kept["widgets"][0]["id"], "side");
        assert_eq!(kept["widgets"][1], newer);
        assert_eq!(saved_after(&saved, |shown| shown["widgets"] = json!([]))["widgets"], json!([newer]));

        let deleted = saved_after(&saved, |shown| shown["discardUnreadable"] = json!(["widgets"]));
        assert_eq!(deleted["widgets"].as_array().unwrap().len(), 1);
        assert_eq!(deleted["widgets"][0]["id"], "side");
    }

    #[test]
    fn saving_keeps_unreadable_values_until_the_user_changes_them() {
        let saved = json!({"shape": "hexagon", "appearance": {"day": "light"}, "taskbar": {"dotCount": "many"}, "placement": {"xRatio": "left"},
            "providerOrder": ["claude", 7], "providerColors": {"claude": "#b85d40", "codex": 7},
            "limitVisibility": {"gemini/main": false, "gemini/other": "compact"}});
        let kept = saved_after(&saved, |shown| shown["scale"] = json!(150));
        assert_eq!(kept["scale"], 150.0);
        for key in ["shape", "appearance", "providerOrder", "providerColors", "limitVisibility"] { assert_eq!(kept[key], saved[key], "{key}"); }
        assert_eq!(kept["taskbar"]["dotCount"], "many");
        assert_eq!(kept["placement"]["x_ratio"], "left");
        assert!(kept["placement"].get("xRatio").is_none());

        let shown = serde_json::to_value(parse_settings(&serde_json::to_vec(&saved).unwrap())).unwrap();
        let mut unread: Vec<_> = shown["loadErrors"].as_object().unwrap().keys().cloned().collect();
        unread.sort();
        assert_eq!(unread, ["appearance", "placement.x_ratio", "providerColors.codex", "providerOrder", "shape", "taskbar.dotCount"]);

        let changed = saved_after(&saved, |shown| {
            shown["shape"] = json!("square");
            shown["providerOrder"] = json!(["codex"]);
            shown["providerColors"] = json!({"codex": "#00745c"});
            shown["limitVisibility"] = json!({"gemini/other": true});
        });
        assert_eq!(changed["shape"], "square");
        assert_eq!(changed["providerOrder"], json!(["codex"]));
        assert_eq!(changed["providerColors"], json!({"codex": "#00745c"}));
        assert_eq!(changed["limitVisibility"], json!({"gemini/other": true}));
    }

    #[test]
    fn saving_over_a_damaged_file_keeps_a_copy_of_it() {
        let root = std::env::temp_dir().join(format!("ai-usage-damaged-settings-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("settings.json");
        for damaged in [&b"{\"theme\":\"terminal\","[..], b"[]"] {
            let settings = parse_settings(damaged);
            assert!(settings.load_errors.contains_key("settings.json"));
            write_settings(path.clone(), &settings, damaged).unwrap();
            assert!(parse_settings(&fs::read(&path).unwrap()).load_errors.is_empty());
            let copy = fs::read_dir(&root).unwrap().map(|entry| entry.unwrap().path()).find(|entry| *entry != path).unwrap();
            assert_eq!(fs::read(&copy).unwrap(), damaged);
            fs::remove_file(copy).unwrap();
        }
        write_settings(path.clone(), &Settings::default(), b"").unwrap();
        write_settings(path.clone(), &Settings::default(), &fs::read(&path).unwrap()).unwrap();
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
#[path = "../../../tests/window-state-path.rs"]
mod label_tests;
