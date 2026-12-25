//! Data locations, private atomic files and locks shared with every other quotacore process.
use crate::json::{self, Object, Value};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// An environment variable that is set to something.
pub fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

pub fn user_home() -> PathBuf {
    std::env::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

pub fn expand_user(path: &str) -> PathBuf {
    match path.strip_prefix('~') {
        Some("") => user_home(),
        Some(rest) if rest.starts_with('/') => user_home().join(rest.trim_start_matches('/')),
        _ => PathBuf::from(path),
    }
}

fn base(xdg: &str, fallback: &str) -> PathBuf {
    match env("QUOTACORE_HOME") {
        Some(path) => expand_user(&path),
        None => env(xdg).map_or_else(|| user_home().join(fallback), PathBuf::from).join("quotacore"),
    }
}

pub fn home_dir() -> PathBuf {
    base("XDG_STATE_HOME", ".local/state")
}

pub fn config_dir() -> PathBuf {
    base("XDG_CONFIG_HOME", ".config")
}

pub fn data_path(name: &str) -> PathBuf {
    home_dir().join(name)
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}

/// Any JSON document; invalid text is an `InvalidData` error.
pub fn read_json(path: &Path) -> io::Result<Value> {
    json::parse_bytes(&fs::read(path)?).map_err(|_| invalid("Expected JSON"))
}

pub fn read_object(path: &Path) -> io::Result<Object> {
    match read_json(path)? {
        Value::Object(object) => Ok(object),
        _ => Err(invalid("Expected a JSON object")),
    }
}

/// Files edited by hand or by other tools may start with a byte order mark.
pub fn read_marked_object(path: &Path) -> Option<Object> {
    let bytes = fs::read(path).ok()?;
    match json::parse_bytes(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).ok()? {
        Value::Object(object) => Some(object),
        _ => None,
    }
}

/// A missing store is empty; a dangling link is an error so it is not replaced.
pub fn read_store(path: &Path) -> io::Result<Object> {
    match read_object(path) {
        Err(error) if error.kind() == ErrorKind::NotFound && !path.is_symlink() => Ok(Object::new()),
        result => result,
    }
}

/// Desktop app settings, read without creating them.
pub fn desktop_settings() -> Object {
    read_object(&desktop_settings_path()).unwrap_or_default()
}

pub fn desktop_settings_path() -> PathBuf {
    let override_path = env("AI_USAGE_DESKTOP_SETTINGS").or_else(|| env("QUOTACORE_DESKTOP_SETTINGS"));
    if let Some(path) = override_path {
        return expand_user(&path);
    }
    if env("QUOTACORE_HOME").is_some() {
        let path = config_dir().join("settings.json");
        // An unreadable file is still the one in use.
        if !fs::metadata(&path).is_err_and(|error| error.kind() == ErrorKind::NotFound) {
            return path;
        }
    }
    let root = if cfg!(target_os = "macos") {
        user_home().join("Library/Application Support")
    } else {
        // The app ignores a relative XDG path, as the specification requires.
        env("XDG_CONFIG_HOME").map(PathBuf::from).filter(|path| path.is_absolute()).unwrap_or_else(|| user_home().join(".config"))
    };
    root.join("ai-usage/settings.json")
}

pub fn setting_enabled(settings: &Object, group: &str, key: &str) -> bool {
    settings.field(group).field(key).is_true()
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name: OsString = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// An exclusive advisory lock, released when dropped.
pub struct Lock(#[allow(dead_code)] File);

pub fn open_private(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    Ok(file)
}

/// Lock `<path>.lock`, whose inode stays the same when the data file is replaced.
pub fn lock(path: &Path) -> io::Result<Lock> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = open_private(&with_suffix(path, ".lock"))?;
    file.lock()?;
    Ok(Lock(file))
}

/// Claims the right to show the widget until the lock is dropped. None while another process has it:
/// the desktop app and the native widget must not cover each other.
pub fn claim_window() -> io::Result<Option<Lock>> {
    fs::create_dir_all(home_dir())?;
    try_lock(&data_path("window.lock"))
}

fn try_lock(path: &Path) -> io::Result<Option<Lock>> {
    let file = open_private(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(Lock(file))),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

pub fn random_bytes<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes)
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A random version 4 UUID without dashes.
pub fn random_id() -> io::Result<String> {
    let mut bytes = random_bytes::<16>()?;
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    Ok(hex(&bytes))
}

/// Replace a file with private contents, all or nothing.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = with_suffix(path, &format!(".{}.tmp", hex(&random_bytes::<6>()?)));
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temporary)?;
    let result = (|| {
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

pub fn atomic_json(path: &Path, value: &Value) -> io::Result<()> {
    let mut text = json::pretty(value);
    if text.contains(json::LONE_SURROGATE) {
        return Err(invalid("Text is not valid Unicode"));
    }
    text.push('\n');
    atomic_write(path, text.as_bytes())
}

pub fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

pub fn update_secret(key: &str, value: Option<&str>) -> io::Result<()> {
    update_secrets(|values| match value {
        Some(value) => values.set(key, value),
        None => {
            values.remove(key);
        }
    })
}

pub fn update_secrets(change: impl FnOnce(&mut Object)) -> io::Result<()> {
    let path = config_dir().join("secrets.json");
    let _lock = lock(&path)?;
    let mut values = read_store(&path)?;
    if values.values().any(|item| item.as_str().is_none()) {
        return Err(invalid("Expected string keys"));
    }
    change(&mut values);
    atomic_json(&path, &values.into())
}

/// `[Errno 2] No such file or directory: 'path'`, the wording scripts already match on.
pub fn describe_error(error: &io::Error, path: Option<&Path>) -> String {
    let Some(code) = error.raw_os_error() else { return error.to_string() };
    let text = error.to_string();
    let text = text.split(" (os error").next().unwrap_or_default();
    match path {
        Some(path) => format!("[Errno {code}] {text}: '{}'", path.display()),
        None => format!("[Errno {code}] {text}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_claim_excludes_others_until_it_is_dropped() {
        let path = std::env::temp_dir().join(format!("quotacore-claim-{}", std::process::id()));
        let first = try_lock(&path).unwrap();
        assert!(first.is_some());
        assert!(try_lock(&path).unwrap().is_none());
        drop(first);
        assert!(try_lock(&path).unwrap().is_some());
        fs::remove_file(&path).unwrap();
    }
}
