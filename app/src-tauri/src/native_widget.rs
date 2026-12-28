//! Starts the native widget of the same package instead of the web one, when the user chose it.
use std::{env, ffi::OsStr, os::unix::process::CommandExt, process::Command};

use serde_json::Value;

const PROGRAM: &str = "ai-usage-native";

/// The key of settings.json; both windows keep it when they save.
const SETTING: &str = "nativeWidget";

/// Call before anything else: this process becomes the native widget and does not return.
pub fn open_if_chosen() {
    let saved = std::fs::read(super::settings_path()).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or(Value::Null);
    if !is_chosen(env::args_os().skip(1), &saved) { return; }
    let Ok(program) = env::current_exe().map(|exe| exe.with_file_name(PROGRAM)) else { return };
    let command = |option| {
        let mut command = Command::new(&program);
        super::host_webkit::leave_bundle(&mut command);
        // Else QUOTACORE_HOME could name another file than the web widget reads.
        command.arg(option).env("AI_USAGE_DESKTOP_SETTINGS", super::settings_path());
        command
    };
    // Asked first: after the exec there is no way back to the web widget. It prints its reason.
    let error = match command("--supported").status() {
        Ok(status) if status.success() => {
            // The web widget does this in its setup, which the exec skips.
            super::migration::run();
            command("--collect").exec().to_string()
        }
        Ok(status) => status.to_string(),
        Err(error) => error.to_string(),
    };
    eprintln!("AI Usage: {} cannot open here, so the web widget opens: {error}", program.display());
}

/// An option decides for one start, the setting for all others.
fn is_chosen(arguments: impl Iterator<Item = impl AsRef<OsStr>>, saved: &Value) -> bool {
    let asked = arguments.filter_map(|argument| match argument.as_ref().to_str() {
        Some("--native") => Some(true),
        Some("--web") => Some(false),
        _ => None,
    }).last();
    asked.unwrap_or(saved[SETTING] == true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_an_explicit_choice_opens_the_native_widget() {
        let none: [&str; 0] = [];
        for saved in [Value::Null, json!({}), json!({"nativeWidget": false}), json!({"nativeWidget": "true"})] {
            assert!(!is_chosen(none.iter(), &saved), "{saved}");
            assert!(is_chosen(["--native"].iter(), &saved), "{saved}");
        }
        let chosen = json!({"nativeWidget": true});
        assert!(is_chosen(["--other"].iter(), &chosen));
        assert!(!is_chosen(["--web"].iter(), &chosen));
    }
}
