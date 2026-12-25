//! Runs the collector inside the app, so Linux needs neither Python nor a process per refresh.
use std::{sync::mpsc, thread, time::Duration};

use super::{collector, load_settings, settings_path};

/// Point the collector at the settings of this app; it runs in this process.
pub(super) fn prepare() {
    std::env::set_var("AI_USAGE_DESKTOP_SETTINGS", settings_path());
}

/// Whether the user kept the built-in collector on.
pub(super) fn is_enabled() -> bool {
    load_settings().native_collector
}

pub(super) fn run(operation: &str, extra: &[String], deadline: Duration, input: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    let arguments: Vec<String> = std::iter::once(operation.to_owned()).chain(extra.iter().cloned()).collect();
    let (sender, receiver) = mpsc::sync_channel(1);
    // A late collection finishes by itself: every provider request has its own time limit.
    // A panic drops the sender, which ends the wait below.
    thread::Builder::new()
        .name("quotacore".into())
        .spawn(move || {
            let result = quotacore::cli::embed(&arguments, input.unwrap_or_default());
            release_freed_memory();
            sender.send(result)
        })
        .map_err(|_| "Collector could not start")?;
    let (code, bytes) = receiver.recv_timeout(deadline).map_err(|_| "Collector timed out or could not be monitored")?;
    collector::accept(Some(code), bytes)
}

/// Reading session logs takes tens of megabytes. glibc keeps what is freed in the heap of the thread that
/// used it, and collections land in different heaps, so without this every heap grows to that size.
fn release_freed_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        extern "C" { fn malloc_trim(pad: usize) -> i32; }
        // SAFETY: may be called from any thread; it only returns unused pages to the system.
        unsafe { malloc_trim(0); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_output_errors_and_deadlines_like_the_separate_process() {
        let limit = Duration::from_secs(10);
        assert_eq!(run("--version", &[], limit, None).unwrap(), format!("{}\n", quotacore::VERSION).as_bytes());
        assert!(run("fictional", &[], limit, None).unwrap_err().contains("doctor"));
        assert!(run("--version", &[], Duration::ZERO, None).unwrap_err().contains("timed out"));
    }
}
