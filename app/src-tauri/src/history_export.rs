use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use chrono::{Local, NaiveDate};
use serde_json::{json, Value};
use tauri::WebviewWindow;

use crate::{collector, collector_command, private_write, settings_path, COLLECTOR_TIMEOUT};

static EXPORT: Mutex<()> = Mutex::new(());

fn default_name(day: NaiveDate, format: &str) -> String {
    format!("ai-usage-history-{day}.{format}")
}

fn initial_directory(remembered: Option<PathBuf>, downloads: Option<PathBuf>) -> Option<PathBuf> {
    remembered
        .into_iter()
        .chain(downloads)
        .find(|path| path.is_absolute() && path.is_dir())
}

fn save_selected(
    selected: Option<PathBuf>,
    export: impl FnOnce(&Path) -> Result<(), String>,
    remember: impl FnOnce(&Path),
) -> Result<Value, String> {
    let Some(path) = selected else {
        return Ok(Value::Null);
    };
    let folder = path
        .parent()
        .filter(|folder| folder.is_absolute())
        .ok_or("Save dialog returned an invalid file path")?;
    export(&path)?;
    remember(folder);
    Ok(json!({ "path": path.to_string_lossy() }))
}

pub(super) fn save(window: &WebviewWindow, format: &str) -> Result<Value, String> {
    let _guard = EXPORT
        .try_lock()
        .map_err(|_| "A history export is already open")?;
    let state = settings_path().with_file_name("history-export-folder.json");
    let last_folder = fs::read(&state)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<OsString>(&bytes).ok())
        .map(PathBuf::from);
    let directory = initial_directory(last_folder, dirs::download_dir());
    let filename = default_name(Local::now().date_naive(), format);
    let selected = choose_file(window, directory, filename, format)?;
    save_selected(
        selected,
        |path| {
            let mut command = collector_command(
                "history",
                &["--export".into(), format.into(), "--out".into()],
            )?;
            command.arg(path);
            collector::run(command, Duration::from_secs(COLLECTOR_TIMEOUT)).map(|_| ())
        },
        |folder| {
            if let Ok(bytes) = serde_json::to_vec(folder.as_os_str()) {
                if private_write(state, bytes).is_err() {
                    eprintln!("Could not remember the history export folder");
                }
            }
        },
    )
}

#[cfg(target_os = "linux")]
fn choose_file(
    window: &WebviewWindow,
    directory: Option<PathBuf>,
    filename: String,
    format: &str,
) -> Result<Option<PathBuf>, String> {
    use gtk::prelude::*;

    let (send, receive) = std::sync::mpsc::channel();
    let parent = window.clone();
    let format = format.to_owned();
    window
        .run_on_main_thread(move || {
            let result = parent
                .gtk_window()
                .map_err(|error| error.to_string())
                .and_then(|parent| {
                    let dialog = gtk::FileChooserNative::new(
                        Some("Save quota history"),
                        Some(&parent),
                        gtk::FileChooserAction::Save,
                        Some("_Save"),
                        Some("_Cancel"),
                    );
                    dialog.set_modal(true);
                    dialog.set_do_overwrite_confirmation(true);
                    let filter = gtk::FileFilter::new();
                    filter.set_name(Some(&format.to_uppercase()));
                    filter.add_pattern(&format!("*.{format}"));
                    dialog.add_filter(filter);
                    if let Some(directory) = directory {
                        dialog.set_current_folder(directory);
                    }
                    dialog.set_current_name(&filename);
                    if dialog.run() == gtk::ResponseType::Accept {
                        dialog
                            .filename()
                            .map(Some)
                            .ok_or_else(|| "No local file selected".into())
                    } else {
                        Ok(None)
                    }
                });
            let _ = send.send(result);
        })
        .map_err(|error| error.to_string())?;
    receive
        .recv()
        .map_err(|_| "Save dialog unavailable".to_string())?
}

#[cfg(windows)]
fn choose_file(
    window: &WebviewWindow,
    directory: Option<PathBuf>,
    filename: String,
    format: &str,
) -> Result<Option<PathBuf>, String> {
    use std::{
        ffi::OsStr,
        os::windows::ffi::{OsStrExt, OsStringExt},
        ptr,
    };
    use windows_sys::Win32::UI::Controls::Dialogs::*;

    fn wide(value: &OsStr) -> Vec<u16> {
        value.encode_wide().chain([0]).collect()
    }

    let owner = window.hwnd().map_err(|error| error.to_string())?;
    let mut buffer = vec![0u16; 32_768];
    for (slot, unit) in buffer.iter_mut().zip(filename.encode_utf16()) {
        *slot = unit;
    }
    let directory = directory.as_deref().map(|path| wide(path.as_os_str()));
    let filter = wide(OsStr::new(&format!(
        "{}\0*.{format}\0",
        format.to_uppercase()
    )));
    let extension = wide(OsStr::new(format));
    let title = wide(OsStr::new("Save quota history"));
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner.0 as _,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: buffer.as_mut_ptr(),
        nMaxFile: buffer.len() as u32,
        lpstrInitialDir: directory.as_ref().map_or(ptr::null(), |path| path.as_ptr()),
        lpstrTitle: title.as_ptr(),
        lpstrDefExt: extension.as_ptr(),
        Flags: OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT,
        ..Default::default()
    };
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        let error = unsafe { CommDlgExtendedError() };
        return if error == 0 {
            Ok(None)
        } else {
            Err(format!("Save dialog failed ({error})"))
        };
    }
    let end = buffer
        .iter()
        .position(|&unit| unit == 0)
        .ok_or("Invalid save dialog path")?;
    Ok(Some(OsString::from_wide(&buffer[..end]).into()))
}

#[cfg(not(any(target_os = "linux", windows)))]
fn choose_file(
    _window: &WebviewWindow,
    _directory: Option<PathBuf>,
    _filename: String,
    _format: &str,
) -> Result<Option<PathBuf>, String> {
    Err("Native history export is unavailable on this platform".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_defaults_use_local_calendar_date_and_available_folder() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
        assert_eq!(default_name(day, "csv"), "ai-usage-history-2026-12-09.csv");
        assert_eq!(
            default_name(day, "json"),
            "ai-usage-history-2026-12-09.json"
        );
        let current = std::env::current_dir().unwrap();
        let fallback = std::env::temp_dir();
        assert_eq!(
            initial_directory(Some(current.clone()), Some(fallback.clone())),
            Some(current)
        );
        assert_eq!(
            initial_directory(Some("obsolete".into()), Some(fallback.clone())),
            Some(fallback)
        );
        assert_eq!(initial_directory(None, None), None);
    }

    #[test]
    fn cancellation_and_failed_export_leave_the_last_folder_alone() {
        assert_eq!(
            save_selected(None, |_| panic!("export"), |_| panic!("remember")),
            Ok(Value::Null)
        );
        let destination = std::env::temp_dir().join("chosen name.json");
        assert!(save_selected(
            Some(destination.clone()),
            |_| Err("write failed".into()),
            |_| panic!("remember")
        )
        .is_err());
        assert_eq!(
            save_selected(
                Some(destination.clone()),
                |path| {
                    assert_eq!(path, destination);
                    Ok(())
                },
                |folder| assert_eq!(folder, destination.parent().unwrap())
            ),
            Ok(json!({ "path": destination.to_string_lossy() }))
        );
    }
}
