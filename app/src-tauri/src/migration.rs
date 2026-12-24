//! Legacy names are confined to this one-time migration module.
use std::{fs, io, path::Path};

pub fn run() {
    #[cfg(debug_assertions)]
    if std::env::var_os("AI_USAGE_TEST_CONFIG_HOME").is_some() { return; }
    if let Some(root) = dirs::config_dir() {
        run_at(&root);
    } else {
        eprintln!("Legacy migration skipped: config directory unavailable");
    }
}

fn run_at(root: &Path) {
    if let Err(error) = migrate(root) {
        eprintln!("Legacy migration failed: {error}");
    }
}

fn migrate(root: &Path) -> io::Result<()> {
    copy_settings(root)?;
    #[cfg(target_os="linux")]
    migrate_login(root)?;
    #[cfg(windows)]
    crate::autostart::migrate().map_err(io::Error::other)?;
    Ok(())
}
fn copy_settings(root: &Path) -> io::Result<()> {
    let dest = root.join("ai-usage");
    let marker = dest.join(".migration-v1");
    if marker.try_exists()? { return Ok(()); }
    fs::create_dir_all(&dest)?;
    for name in ["settings.json", "window.json"] {
        let source = root.join("ai-quota-widget").join(name);
        let target = dest.join(name);
        if !target.try_exists()? && is_file(&source)? {
            let mut input = fs::File::open(source)?;
            let expected = input.metadata()?.len();
            publish_new(&target, |file| {
                if io::copy(&mut input, file)? != expected {
                    return Err(io::Error::other("Legacy file changed while copying"));
                }
                Ok(())
            })?;
        }
    }
    fs::write(marker, b"1")
}

fn is_file(path: &Path) -> io::Result<bool> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(metadata.is_file()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn publish_new(target: &Path, write: impl FnOnce(&mut fs::File) -> io::Result<()>) -> io::Result<()> {
    super::private_publish(target, write, |temporary, path| {
        // Publish the completed file without replacing a new setting written in parallel.
        match fs::hard_link(temporary, path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            other => other,
        }
    })
}

#[cfg(target_os="linux")]
fn legacy_login_enabled(text: &str) -> Option<bool> {
    let mut owned = false;
    let mut executable = false;
    let mut enabled = true;
    let entry = text.lines().map(str::trim)
        .skip_while(|line| *line != "[Desktop Entry]").skip(1)
        .take_while(|line| !line.starts_with('['));
    for (key, value) in entry.filter_map(|line| line.split_once('=')) {
        match (key.trim(), value.trim()) {
            ("Name", name) => owned = name == "AI Quota Widget",
            ("Exec", value) => executable = !value.is_empty(),
            ("Hidden", "true") | ("X-GNOME-Autostart-enabled", "false") => enabled = false,
            _ => {}
        }
    }
    (owned && executable).then_some(enabled)
}

#[cfg(target_os = "linux")]
fn publish_login(path: &Path, exe: &Path) -> io::Result<()> {
    use io::Write;
    let content = crate::linux::autostart_contents(exe, crate::linux::extracts_appimage()).map_err(io::Error::other)?;
    publish_new(path, |file| file.write_all(content.as_bytes()))
}

#[cfg(target_os="linux")]
fn migrate_login(root: &Path) -> io::Result<()> {
    for name in ["ai-quota-widget.desktop", "dev.aiquota.widget.desktop"] {
        let old = root.join("autostart").join(name);
        if !is_file(&old)? { continue; }
        let text = match fs::read_to_string(&old) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            result => result?,
        };
        let Some(enabled) = legacy_login_enabled(&text) else { continue; };
        let new = root.join("autostart/ai-usage.desktop");
        if enabled && !new.try_exists()? {
            let exe = std::env::var_os("APPIMAGE").map(std::path::PathBuf::from)
                .map_or_else(std::env::current_exe, Ok)?;
            publish_login(&new, &exe)?;
        }
        match fs::remove_file(old) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            result => result?,
        }
    }
    Ok(())
}
#[cfg(windows)]
pub const OLD_RUN_NAME: &str = "AI Quota Widget";

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn migrated_legacy_settings_load_with_current_defaults() {
        let root = crate::settings_tests::WriteTestDir::new("migration-legacy-settings");
        let source = root.0.join("ai-quota-widget");
        fs::create_dir(&source).unwrap();
        let legacy = br#"{
            "position": "Free",
            "scale": 82,
            "placement": {"monitor": "Side", "xRatio": 0.25, "yRatio": 0.75}
        }"#;
        let geometry = br#"{"x":-1280,"y":48,"width":340,"height":640}"#;
        fs::write(source.join("settings.json"), legacy).unwrap();
        fs::write(source.join("window.json"), geometry).unwrap();

        copy_settings(&root.0).unwrap();

        let dest = root.0.join("ai-usage");
        let settings = crate::parse_settings(&fs::read(dest.join("settings.json")).unwrap());
        assert_eq!(settings.position, "Free");
        assert_eq!(settings.scale, 82.0);
        assert_eq!(settings.placement.monitor.as_deref(), Some("Side"));
        assert_eq!((settings.placement.x_ratio, settings.placement.y_ratio), (0.25, 0.75));
        assert_eq!(settings.placement.disconnected, "primary");
        assert!(settings.user_palettes.is_empty());
        assert_eq!(fs::read(dest.join("window.json")).unwrap().as_slice(), geometry);
    }

    #[test]
    fn interrupted_copy_is_invisible_and_migration_can_retry() {
        let root = crate::settings_tests::WriteTestDir::new("migration-retry");
        let source = root.0.join("ai-quota-widget");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("settings.json"), b"complete").unwrap();
        let target = root.0.join("ai-usage/settings.json");

        let error = publish_new(&target, |file| {
            file.write_all(b"partial")?;
            assert!(!target.exists());
            Err(io::Error::new(io::ErrorKind::Interrupted, "fixture interruption"))
        }).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert_eq!(fs::read_dir(target.parent().unwrap()).unwrap().count(), 0);
        copy_settings(&root.0).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"complete");
    }

    #[test]
    fn concurrent_target_is_preserved_at_publication() {
        let root = crate::settings_tests::WriteTestDir::new("migration-concurrent");
        let target = root.0.join("settings.json");
        publish_new(&target, |file| {
            file.write_all(b"legacy")?;
            fs::write(&target, b"current")
        }).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"current");
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }

    #[test]
    fn copies_once_preserves_source_and_existing_settings() {
        let root = std::env::temp_dir().join(format!("ai-usage-migration-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("ai-quota-widget")).unwrap();
        fs::create_dir_all(root.join("ai-usage")).unwrap();
        fs::write(root.join("ai-quota-widget/settings.json"), b"old").unwrap();
        fs::write(root.join("ai-quota-widget/window.json"), b"geometry").unwrap();
        fs::write(root.join("ai-usage/settings.json"), b"new").unwrap();
        copy_settings(&root).unwrap();
        assert_eq!(fs::read(root.join("ai-usage/settings.json")).unwrap(), b"new");
        assert_eq!(fs::read(root.join("ai-usage/window.json")).unwrap(), b"geometry");
        assert_eq!(fs::read(root.join("ai-quota-widget/settings.json")).unwrap(), b"old");
        fs::remove_file(root.join("ai-usage/window.json")).unwrap();
        copy_settings(&root).unwrap();
        assert!(!root.join("ai-usage/window.json").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn source_metadata_error_leaves_migration_retryable() {
        let root = crate::settings_tests::WriteTestDir::new("migration-source-metadata");
        let legacy = root.0.join("ai-quota-widget");
        fs::create_dir(&legacy).unwrap();
        let source = legacy.join("settings.json");
        std::os::unix::fs::symlink("settings.json", &source).unwrap();
        run_at(&root.0);
        assert!(!root.0.join("ai-usage/.migration-v1").exists());
        assert!(fs::symlink_metadata(&source).unwrap().is_symlink());
        fs::remove_file(&source).unwrap();
        fs::write(source, b"legacy").unwrap();
        run_at(&root.0);
        assert_eq!(fs::read(root.0.join("ai-usage/settings.json")).unwrap(), b"legacy");
        assert_eq!(fs::read(root.0.join("ai-usage/.migration-v1")).unwrap(), b"1");
    }

    #[test]
    fn missing_legacy_files_allow_migration_to_complete() {
        let root = crate::settings_tests::WriteTestDir::new("migration-no-legacy");
        copy_settings(&root.0).unwrap();
        let target = root.0.join("ai-usage");
        assert_eq!(fs::read(target.join(".migration-v1")).unwrap(), b"1");
        assert!(!target.join("settings.json").exists());
        assert!(!target.join("window.json").exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn login_migration_leaves_unrelated_or_incomplete_desktop_entries() {
        let root = crate::settings_tests::WriteTestDir::new("migration-unrelated-login");
        let autostart = root.0.join("autostart");
        fs::create_dir(&autostart).unwrap();
        let old = autostart.join("ai-quota-widget.desktop");
        for text in [
            "[Desktop Entry]\nName=Other\nExec=other\n[Desktop Action Legacy]\nName=AI Quota Widget\nExec=old\n",
            "[Desktop Entry]\nName=AI Quota Widget\nExec=   \n",
        ] {
            fs::write(&old, text).unwrap();
            migrate_login(&root.0).unwrap();
            assert_eq!(fs::read_to_string(&old).unwrap(), text);
            assert!(!autostart.join("ai-usage.desktop").exists());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn login_migration_preserves_disabled_and_existing_registration() {
        let root = crate::settings_tests::WriteTestDir::new("migration-disabled-login");
        let autostart = root.0.join("autostart");
        fs::create_dir(&autostart).unwrap();
        let old = autostart.join("ai-quota-widget.desktop");
        let new = autostart.join("ai-usage.desktop");
        let disabled = "[Desktop Entry]\nName=AI Quota Widget\nExec=old\nHidden=true\n";
        let existing = "[Desktop Entry]\nName=AI Usage\nExec=current\n";
        fs::write(&old, disabled).unwrap();
        migrate_login(&root.0).unwrap();
        assert!(!old.exists());
        assert!(!new.exists());
        fs::write(&new, existing).unwrap();
        fs::write(&old, disabled).unwrap();
        migrate_login(&root.0).unwrap();
        assert!(!old.exists());
        assert_eq!(fs::read_to_string(&new).unwrap(), existing);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn login_publication_preserves_a_concurrently_created_registration() {
        let root = crate::settings_tests::WriteTestDir::new("migration-login-publication");
        let target = root.0.join("ai-usage.desktop");
        let existing = b"[Desktop Entry]\nName=AI Usage\nExec=current\n";
        assert!(!target.exists());
        fs::write(&target, existing).unwrap();
        publish_login(&target, Path::new("/example/ai-usage")).unwrap();
        assert_eq!(fs::read(&target).unwrap(), existing);
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn login_status_uses_only_the_main_desktop_entry() {
        let entry = "[Desktop Entry]\n Name = AI Quota Widget \n Exec = old \n";
        let action = "[Desktop Action Legacy]\nHidden=true\n";
        assert_eq!(legacy_login_enabled(&format!("{entry}{action}")), Some(true));
        assert_eq!(legacy_login_enabled(&format!("{entry}X-GNOME-Autostart-enabled = false\n{action}")), Some(false));
    }

    #[cfg(target_os="linux")]
    #[test]
    fn migrates_only_our_login_entries() {
        let root = std::env::temp_dir().join(format!("ai-usage-login-migration-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("autostart")).unwrap();
        let old = root.join("autostart/ai-quota-widget.desktop");
        fs::write(&old, "[Desktop Entry]\nName=Other\nExec=other\n").unwrap();
        migrate_login(&root).unwrap(); assert!(old.exists());
        fs::write(&old, "[Desktop Entry]\nName=AI Quota Widget\nExec=old\n").unwrap();
        migrate_login(&root).unwrap(); assert!(!old.exists());
        let new = fs::read_to_string(root.join("autostart/ai-usage.desktop")).unwrap();
        assert!(new.contains("Name=AI Usage")); assert!(!new.contains("Exec=old"));
        fs::remove_dir_all(root).unwrap();
    }
}
