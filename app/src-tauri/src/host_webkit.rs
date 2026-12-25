//! Lets the AppImage run on the distribution's WebKitGTK when that is newer than the bundled copy.
//!
//! The bundled engine stays at the build image's version, and 2.50.6 loses about 2 MB on every
//! redraw. Setting `AI_USAGE_WEBKIT=bundled` keeps the bundled engine.
use std::{env, ffi::OsString, os::unix::process::CommandExt, path::{Path, PathBuf}, process::{Command, Stdio}};

const ENGINE: &str = "AI_USAGE_WEBKIT";
const PROBE: &str = "AI_USAGE_WEBKIT_PROBE";
const LIBRARY: &str = "libwebkit2gtk-4.1.so.0";
/// Paths into the bundled libraries, exported by the AppImage launcher and its GTK hook.
const BUNDLED_PATHS: [&str; 10] = ["GTK_DATA_PREFIX", "GSETTINGS_SCHEMA_DIR", "GI_TYPELIB_PATH", "GIO_MODULE_DIR",
    "GTK_EXE_PREFIX", "GTK_PATH", "GTK_IM_MODULE_FILE", "GDK_PIXBUF_MODULE_FILE",
    "GST_PLUGIN_SYSTEM_PATH", "GST_PLUGIN_SYSTEM_PATH_1_0"];

type Version = (u32, u32, u32);

/// Call first in `main`: it edits the environment, which is only safe before threads start.
pub fn select() {
    if env::var_os(PROBE).is_some() {
        let (major, minor, micro) = loaded_version();
        println!("{major}.{minor}.{micro}");
        std::process::exit(0);
    }
    let engine = env::var(ENGINE).unwrap_or_default();
    if engine == "host" {
        // The loader is done with these; provider CLIs and Python must not inherit them.
        env::remove_var(ENGINE);
        match env::var_os("LD_LIBRARY_PATH").and_then(|paths| without_first(&paths)) {
            Some(paths) => env::set_var("LD_LIBRARY_PATH", paths),
            None => env::remove_var("LD_LIBRARY_PATH"),
        }
        return;
    }
    let Ok(exe) = env::current_exe() else { return };
    if engine == "bundled" { return }
    let Some(root) = bundle_root(&exe) else { return };
    let Some(directory) = host_directory() else { return };
    let command = || {
        let mut command = Command::new(&exe);
        command.env("LD_LIBRARY_PATH", host_paths(&directory, &env::var_os("LD_LIBRARY_PATH").unwrap_or_default(), &root));
        for name in BUNDLED_PATHS { command.env_remove(name); }
        command
    };
    // LD_BIND_NOW makes a host stack that lacks a needed symbol fail here instead of later.
    let probe = command().env(PROBE, "1").env("LD_BIND_NOW", "1").stdin(Stdio::null()).stderr(Stdio::null()).output();
    let host = probe.ok().filter(|out| out.status.success()).and_then(|out| parse_version(&String::from_utf8_lossy(&out.stdout)));
    if host.is_some_and(|host| host > loaded_version()) {
        // Returns only on failure; the bundled engine then starts as before.
        let error = command().args(env::args_os().skip(1)).env(ENGINE, "host").exec();
        eprintln!("AI Usage: could not start with the system WebKitGTK: {error}");
    }
}

/// Lets a program that uses nothing of the AppImage's libraries start without the paths to them.
pub fn leave_bundle(command: &mut Command) {
    let Some(root) = env::var_os("APPDIR").and_then(|path| Path::new(&path).canonicalize().ok()) else { return };
    let kept: Vec<_> = outside(&env::var_os("LD_LIBRARY_PATH").unwrap_or_default(), &root).collect();
    match env::join_paths(&kept) {
        Ok(paths) if !kept.is_empty() => command.env("LD_LIBRARY_PATH", paths),
        _ => command.env_remove("LD_LIBRARY_PATH"),
    };
    for name in BUNDLED_PATHS { command.env_remove(name); }
}

fn outside<'a>(paths: &'a OsString, root: &'a Path) -> impl Iterator<Item = PathBuf> + 'a {
    env::split_paths(paths).filter(move |path| !path.as_os_str().is_empty() && !path.starts_with(root))
}

fn loaded_version() -> Version {
    use webkit2gtk::ffi::{webkit_get_major_version, webkit_get_micro_version, webkit_get_minor_version};
    // SAFETY: these functions take no arguments and only return build constants.
    unsafe { (webkit_get_major_version(), webkit_get_minor_version(), webkit_get_micro_version()) }
}

/// The AppImage's directory when this process runs from one that carries its own engine.
fn bundle_root(exe: &Path) -> Option<PathBuf> {
    let root = Path::new(&env::var_os("APPDIR")?).canonicalize().ok()?;
    (exe.starts_with(&root) && exe.parent()?.join("../lib").join(LIBRARY).exists()).then_some(root)
}

/// Puts the host directory first and drops the launcher's entries: WebKit's helper processes would
/// otherwise load the bundled engine and never show the page.
fn host_paths(directory: &Path, current: &OsString, root: &Path) -> OsString {
    env::join_paths(std::iter::once(directory.to_path_buf()).chain(outside(current, root))).unwrap_or_else(|_| directory.into())
}

fn host_directory() -> Option<PathBuf> {
    // Debian keeps ldconfig outside a normal user's PATH.
    ["ldconfig", "/sbin/ldconfig", "/usr/sbin/ldconfig"].iter().find_map(|program| {
        let out = Command::new(program).arg("-p").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
        library_directory(&String::from_utf8_lossy(&out.stdout))
    })
}

fn library_directory(cache: &str) -> Option<PathBuf> {
    cache.lines().filter(|line| line.contains("x86-64")).find_map(|line| {
        let (name, path) = line.split_once("=>")?;
        (name.split_whitespace().next() == Some(LIBRARY)).then(|| Path::new(path.trim()).parent().map(Path::to_path_buf))?
    })
}

fn parse_version(text: &str) -> Option<Version> {
    let mut parts = text.trim().split('.').map(|part| part.parse().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

fn without_first(paths: &OsString) -> Option<OsString> {
    let rest: Vec<_> = env::split_paths(paths).skip(1).collect();
    if rest.is_empty() { None } else { env::join_paths(rest).ok() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_64_bit_library_directory() {
        let cache = "2 libs found in cache `/etc/ld.so.cache'\n\
            \tlibwebkit2gtk-4.1.so.0 (libc6) => /usr/lib32/libwebkit2gtk-4.1.so.0\n\
            \tlibwebkit2gtk-4.1.so.0 (libc6,x86-64) => /lib/x86_64-linux-gnu/libwebkit2gtk-4.1.so.0\n";
        assert_eq!(library_directory(cache), Some("/lib/x86_64-linux-gnu".into()));
        assert_eq!(library_directory("\tlibwebkit2gtk-4.0.so.37 (libc6,x86-64) => /usr/lib/libwebkit2gtk-4.0.so.37\n"), None);
        assert_eq!(library_directory(""), None);
    }

    #[test]
    fn compares_versions_as_numbers() {
        assert!(parse_version("2.54.5\n") > Some((2, 50, 6)));
        assert!(parse_version("2.100.0") > Some((2, 54, 5)));
        for text in ["", "2.54", "2.54.5.1", "2.x.1", "error"] { assert_eq!(parse_version(text), None, "{text}"); }
    }

    #[test]
    fn drops_the_bundled_library_directories() {
        let paths = |current: &str| host_paths(Path::new("/usr/lib"), &current.into(), Path::new("/tmp/.mount_a"));
        assert_eq!(paths("/tmp/.mount_a/usr/lib/:/tmp/.mount_a//lib64/:"), "/usr/lib");
        assert_eq!(paths("/tmp/.mount_a/usr/lib/:/opt/cuda:/tmp/.mount_ab"), "/usr/lib:/opt/cuda:/tmp/.mount_ab");
        assert_eq!(paths(""), "/usr/lib");
    }

    #[test]
    fn restores_the_library_path_of_the_caller() {
        assert_eq!(without_first(&"/usr/lib".into()), None);
        assert_eq!(without_first(&"/usr/lib:/opt/a:/opt/b".into()), Some("/opt/a:/opt/b".into()));
    }
}
