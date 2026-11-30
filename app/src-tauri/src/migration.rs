//! Legacy names are confined to this one-time migration module.
use std::{fs, io, path::Path};

pub fn run() -> Result<(), io::Error> {
    #[cfg(debug_assertions)]
    if std::env::var_os("AI_USAGE_TEST_CONFIG_HOME").is_some() { return Ok(()); }
    let root = dirs::config_dir().ok_or_else(|| io::Error::other("Config directory unavailable"))?;
    copy_settings(&root)?;
    #[cfg(target_os="linux")]
    migrate_login(&root)?;
    #[cfg(windows)]
    crate::autostart::migrate().map_err(io::Error::other)?;
    Ok(())
}
fn copy_settings(root: &Path) -> io::Result<()> {
    let dest = root.join("ai-usage");
    let marker = dest.join(".migration-v1");
    if marker.exists() { return Ok(()); }
    fs::create_dir_all(&dest)?;
    for name in ["settings.json", "window.json"] {
        let source = root.join("ai-quota-widget").join(name);
        let target = dest.join(name);
        if source.is_file() && !target.exists() {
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
fn migrate_login(root: &Path) -> io::Result<()> {
    for name in ["ai-quota-widget.desktop", "dev.aiquota.widget.desktop"] {
        let old = root.join("autostart").join(name);
        if !old.is_file() { continue; }
        let text = fs::read_to_string(&old)?;
        // Only claim entries bearing our old application name and an Exec field.
        if !text.lines().any(|l| l == "Name=AI Quota Widget") || !text.lines().any(|l| l.starts_with("Exec=")) { continue; }
        let new = root.join("autostart/ai-usage.desktop");
        if !new.exists() {
            let enabled = !text.lines().any(|l| matches!(l.trim(), "Hidden=true" | "X-GNOME-Autostart-enabled=false"));
            crate::linux::write_autostart(&new, &std::env::var_os("APPIMAGE").map(std::path::PathBuf::from).unwrap_or(std::env::current_exe()?), enabled).map_err(io::Error::other)?;
        }
        fs::remove_file(old)?;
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
