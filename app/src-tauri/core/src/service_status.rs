//! Opt-in, anonymous provider status checks shared by all collector processes.
use crate::http;
use crate::json::{self, Object, Value};
use crate::obj;
use crate::paths::{atomic_json, data_path, desktop_settings, lock, read_store, setting_enabled};
use crate::time::epoch_now;
use crate::value::plain_number;
use std::io;
use std::process::{Command, Stdio};
use std::time::Duration;

const INTERVAL: f64 = 600.0;

fn host(provider: &str) -> Option<&'static str> {
    Some(match provider {
        "claude" | "anthropic_admin" => "status.claude.com",
        "codex" | "openai_admin" => "status.openai.com",
        "copilot" => "www.githubstatus.com",
        _ => return None,
    })
}

pub fn is_enabled() -> bool {
    setting_enabled(&desktop_settings(), "status_badge", "enabled")
}

fn indicator(status: &Value) -> Option<&str> {
    status.text("indicator").filter(|text| matches!(*text, "minor" | "major" | "critical" | "maintenance"))
}

fn fetch_indicator(host: &str) -> Option<String> {
    let options = http::Options { headers: &[("User-Agent", "AI Usage")], timeout: Duration::from_secs(5), proxy: false };
    let body = http::get(&format!("https://{host}/api/v2/status.json"), &options).ok()?;
    indicator(json::parse_bytes(&body).ok()?.field("status")).map(str::to_owned)
}

fn is_active(provider: &Object) -> bool {
    !matches!(provider.text("state"), Some("DISABLED" | "NOT_INSTALLED"))
}

fn cache() -> Object {
    read_store(&data_path("service-status.json")).unwrap_or_default()
}

fn is_fresh(entry: &Value, now: f64) -> bool {
    plain_number(entry.field("checked_at")).is_some_and(|stamp| now - INTERVAL < stamp && stamp <= now)
}

pub fn attach_cached<'a>(providers: impl IntoIterator<Item = &'a mut Object>) {
    let (cache, now) = (cache(), epoch_now());
    for provider in providers {
        provider.remove("service_status");
        let host = provider.text("id").and_then(host).filter(|_| is_active(provider));
        let entry = host.map(|host| cache.field(host)).filter(|entry| is_fresh(entry, now) && indicator(entry).is_some());
        if let Some(entry) = entry {
            provider.set("service_status", entry);
        }
    }
}

/// Status pages of the active providers that were not checked recently.
pub fn due_hosts(providers: &Value) -> Vec<&'static str> {
    let (cache, now) = (cache(), epoch_now());
    let mut due = Vec::new();
    for host in providers.objects().filter(|p| is_active(p)).filter_map(|p| host(p.text("id")?)) {
        if !due.contains(&host) && !is_fresh(cache.field(host), now) {
            due.push(host);
        }
    }
    due
}

fn refresh_cache(hosts: &[&'static str]) -> io::Result<bool> {
    let path = data_path("service-status.json");
    let now = epoch_now();
    let due: Vec<&str> = {
        let _lock = lock(&path)?;
        let mut cache = cache();
        let due: Vec<&str> = hosts.iter().copied().filter(|host| !is_fresh(cache.field(host), now)).collect();
        if due.is_empty() {
            return Ok(false);
        }
        for host in &due {
            cache.set(host, obj! { "checked_at" => now, "indicator" => Value::Null });
        }
        // Claim before network I/O so another process cannot repeat the same request.
        atomic_json(&path, &cache.into())?;
        due
    };
    let indicators: Vec<Option<String>> = std::thread::scope(|scope| {
        let workers: Vec<_> = due.iter().map(|host| scope.spawn(|| fetch_indicator(host))).collect();
        workers.into_iter().map(|worker| worker.join().unwrap_or_default()).collect()
    });
    let _lock = lock(&path)?;
    let mut cache = cache();
    for (host, indicator) in due.iter().zip(indicators) {
        let entry = cache.get_mut(host).and_then(Value::as_object_mut);
        if let Some(entry) = entry.filter(|entry| plain_number(entry.field("checked_at")) == Some(now)) {
            entry.set("indicator", indicator);
        }
    }
    atomic_json(&path, &cache.into())?;
    Ok(true)
}

/// Check the hosts and add their status to the stored snapshot.
pub fn refresh_snapshot(hosts: &[String]) -> io::Result<()> {
    let known = ["status.claude.com", "status.openai.com", "www.githubstatus.com"];
    let hosts: Vec<&str> = known.into_iter().filter(|known| hosts.iter().any(|host| host == known)).collect();
    if !refresh_cache(&hosts)? {
        return Ok(());
    }
    let path = data_path("snapshot.json");
    let _lock = lock(&path)?;
    if !is_enabled() {
        return Ok(());
    }
    let before = read_store(&path)?;
    let mut snapshot = before.clone();
    let Some(Value::Array(providers)) = snapshot.get_mut("providers") else { return Ok(()) };
    let is_record = |p: &Value| p.as_object().is_some_and(|p| p.contains("id") && p.contains("state"));
    if !providers.iter().all(is_record) {
        return Ok(());
    }
    attach_cached(providers.iter_mut().filter_map(Value::as_object_mut));
    if snapshot == before { Ok(()) } else { atomic_json(&path, &snapshot.into()) }
}

/// Check due status pages in the background, so a collector never waits for them.
pub fn schedule(providers: &Value) {
    let due = if is_enabled() { due_hosts(providers) } else { Vec::new() };
    if due.is_empty() {
        return;
    }
    if crate::console::is_embedded() {
        let due: Vec<String> = due.into_iter().map(str::to_owned).collect();
        std::thread::spawn(move || refresh_snapshot(&due));
    } else if let Ok(program) = std::env::current_exe() {
        let mut command = Command::new(program);
        // The snapshot is still useful without a status badge.
        let _ = crate::process::spawn_detached(command.arg("service-status").args(due).stdin(Stdio::null()));
    }
}
