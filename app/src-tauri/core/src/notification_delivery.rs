//! Desktop and webhook transports for quota notifications.
use crate::http;
use crate::json::{self, Object, Value};
use crate::notifications::{KINDS, WEBHOOK_TARGET_KEY, acknowledge, is_quiet, pending_delivery};
use crate::obj;
use crate::paths::{atomic_json, config_dir, data_path, desktop_settings, lock, random_id, read_store, update_secrets};
use crate::time::Stamp;
use crate::value::{general, number, truthy};
use std::io::{self, ErrorKind};
use std::net::Ipv6Addr;
use std::process::{Command, Stdio};
use std::time::Duration;

const WEBHOOK_KEY: &str = "notification_webhook";
const WEBHOOK_TIMEOUT: Duration = Duration::from_secs(5);
const FORMATS: [&str; 3] = ["json", "slack", "discord"];

/// HTTPS, or plain HTTP to this computer; never with credentials in the address.
pub fn is_valid_webhook(url: &str) -> bool {
    let is_plain = |b: u8| b.is_ascii_graphic() && !matches!(b, b'\\' | b'#');
    let Some((scheme, rest)) = url.split_once("://").filter(|_| url.len() <= 4096 && url.bytes().all(is_plain)) else {
        return false;
    };
    let authority = rest.split(['/', '?']).next().unwrap_or_default();
    let (host, port) = match authority.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
        Some((host, port)) if host.parse::<Ipv6Addr>().is_ok() => (host, port.strip_prefix(':').unwrap_or(port)),
        Some(_) => return false,
        None => authority.split_once(':').unwrap_or((authority, "")),
    };
    let is_port = port.is_empty() || (port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok_and(|p| p > 0));
    let is_allowed = match scheme.to_ascii_lowercase().as_str() {
        "https" => true,
        "http" => host.eq_ignore_ascii_case("localhost"),
        _ => false,
    };
    is_allowed && is_port && !host.is_empty() && !authority.contains('@')
}

/// The saved URL with the opaque id of the destination it belongs to.
fn webhook_target() -> (Option<String>, Value) {
    let data = read_store(&config_dir().join("secrets.json")).unwrap_or_default();
    let url = data.text(WEBHOOK_KEY).filter(|url| is_valid_webhook(url)).map(str::to_owned);
    (url, data.field(WEBHOOK_TARGET_KEY).clone())
}

pub fn has_webhook() -> bool {
    webhook_target().0.is_some()
}

pub fn set_webhook(url: Option<&str>) -> bool {
    if url.is_some_and(|url| !is_valid_webhook(url)) {
        return false;
    }
    let Ok(target) = random_id() else { return false };
    let replace = |values: &mut Object| match url {
        // Pending alerts carry this id, so a new destination never receives the old one's alerts.
        Some(url) if values.text(WEBHOOK_KEY) != Some(url) => {
            values.set(WEBHOOK_KEY, url);
            values.set(WEBHOOK_TARGET_KEY, target);
        }
        Some(_) => {}
        None => {
            values.remove(WEBHOOK_KEY);
            values.remove(WEBHOOK_TARGET_KEY);
        }
    };
    update_secrets(replace).is_ok()
}

fn used_text(event: &Object) -> String {
    general(number(event.field("used_percent")).unwrap_or_default())
}

fn webhook_payload(event: &Object, format: &str) -> Object {
    let keys = ["provider", "window", "used_percent", "resets_at", "kind", "level"];
    let shown = keys.iter().filter(|key| **key != "level" || event.text("kind") == Some("threshold"));
    let fields: Object = shown.map(|key| ((*key).to_owned(), event.field(key).clone())).collect();
    if format == "json" {
        return fields;
    }
    let text = |key: &str| fields.text(key).unwrap_or_default();
    let reset = fields.text("resets_at").unwrap_or("—");
    let mut line = format!("{} · {} · {}% · {reset} · {}", text("provider"), text("window"), used_text(event), text("kind"));
    if let Some(level) = fields.get("level").and_then(number) {
        line += &format!(" {level}%");
    }
    let key = if format == "slack" { "text" } else { "content" };
    obj! { key => line }
}

fn send_webhook(url: &str, format: &Value, event: &Object) -> bool {
    let format = if format.is_null() { Some("json") } else { format.as_str() };
    let Some(format) = format.filter(|format| FORMATS.contains(format)) else { return false };
    let body = json::line(&webhook_payload(event, format).into());
    if body.contains(json::LONE_SURROGATE) {
        return false;
    }
    let options = http::Options { headers: &[("Content-Type", "application/json")], timeout: WEBHOOK_TIMEOUT, proxy: false };
    http::post(url, body.as_bytes(), &options).is_ok()
}

fn desktop_message(event: &Object) -> (String, String) {
    let text = |key: &str| event.text(key).unwrap_or_default();
    let title = format!("{} · {}", text("provider"), text("window"));
    let body = match text("kind") {
        "test" => return ("AI Usage · Test notification".into(), "Desktop notifications are working.".into()),
        "threshold" => match number(event.field("level")).unwrap_or_default() {
            100.0 => "Limit reached.".to_owned(),
            level => format!("{}% used. {level}% threshold crossed.", used_text(event)),
        },
        "forecast" => "Usage is on pace to run out before reset.".into(),
        "reset" => "Quota renewed.".into(),
        _ => "More than half your quota is unused. It resets within 24 hours.".into(),
    };
    (title, body)
}

fn send_desktop(event: &Object) -> bool {
    let (title, body) = desktop_message(event);
    crate::desktop_notification::show(&title, &body)
}

type Results = Vec<(&'static str, bool)>;

fn record(results: &mut Results, channel: &'static str, ok: bool) {
    match results.iter_mut().find(|(name, _)| *name == channel) {
        Some((_, all)) => *all &= ok,
        None => results.push((channel, ok)),
    }
}

fn failed(results: &Results) -> Vec<&'static str> {
    results.iter().filter(|(_, ok)| !ok).map(|(channel, _)| *channel).collect()
}

/// Channels that started failing; a channel is reported once until it works again.
fn new_failures(results: &Results) -> io::Result<Vec<&'static str>> {
    let path = data_path("notification-delivery.json");
    let _lock = lock(&path)?;
    let previous = match read_store(&path) {
        Err(error) if error.kind() != ErrorKind::InvalidData => return Err(error),
        result => result.unwrap_or_default(),
    };
    let mut failures = failed(results);
    failures.retain(|channel| !truthy(previous.field(channel)));
    let mut state = previous.clone();
    for (channel, ok) in results {
        if *ok {
            state.remove(channel);
        } else if failures.contains(channel) {
            state.set(channel, Stamp::now().local().map(Stamp::iso));
        }
    }
    if state != previous {
        atomic_json(&path, &state.into())?;
    }
    Ok(failures)
}

fn delivery_channels(entry: &Object) -> Vec<&'static str> {
    let channels = entry.field("channels").as_array().unwrap_or_default();
    ["desktop", "webhook"].into_iter().filter(|name| channels.iter().any(|c| c.as_str() == Some(name))).collect()
}

fn deliver_channel(id: &str, entry: &Object, channel: &'static str, settings: &Object) -> io::Result<Option<bool>> {
    let empty = Object::new();
    let event = entry.field("event").as_object().unwrap_or(&empty);
    let webhook = settings.field("webhook");
    let kind = event.text("kind").unwrap_or_default();
    let mut url = None;
    let mut is_obsolete = !settings.field("enabled").is_true() || !settings.field(kind).is_true();
    if channel == "webhook" && !is_obsolete {
        // Read the destination after the queue: a mismatch belongs to an earlier URL.
        let target;
        (url, target) = webhook_target();
        is_obsolete = !webhook.field("enabled").is_true() || *entry.field("webhook_target") != target;
    }
    if is_obsolete {
        acknowledge(id, channel)?;
        return Ok(None);
    }
    if is_quiet(settings, Stamp::now()) {
        return Ok(None);
    }
    let ok = match channel {
        "desktop" => send_desktop(event),
        _ => url.is_some_and(|url| send_webhook(&url, webhook.field("format"), event)),
    };
    if ok {
        acknowledge(id, channel)?;
    }
    Ok(Some(ok))
}

fn deliver_pending(events: &[Object], settings: &Object, desktop_only: bool) -> io::Result<Results> {
    let mut results = Vec::new();
    let mut ids: Vec<&str> = Vec::new();
    for id in events.iter().filter_map(|event| event.text("_id")) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    // Serialize transport across collectors without holding the observation lock during I/O.
    let _lock = lock(&data_path("notification-worker"))?;
    for id in ids {
        let Some(entry) = pending_delivery(id)? else { continue };
        for channel in delivery_channels(&entry) {
            if desktop_only && channel != "desktop" {
                continue;
            }
            // A refresh or visibility change can remove an alert during an earlier delivery.
            let is_current = pending_delivery(id)?.is_some_and(|entry| delivery_channels(&entry).contains(&channel));
            if !is_current {
                continue;
            }
            if let Some(ok) = deliver_channel(id, &entry, channel, settings)? {
                record(&mut results, channel, ok);
            }
        }
    }
    Ok(results)
}

fn report(results: Results, failures: Vec<&'static str>) -> Object {
    let results: Object = results.into_iter().map(|(channel, ok)| (channel.to_owned(), ok.into())).collect();
    obj! { "results" => results, "failures" => failures }
}

/// Send events given directly instead of from the queue.
fn send_all(events: &[&Object], webhook: &Value, desktop_only: bool) -> Results {
    let mut results = vec![("desktop", true)];
    events.iter().for_each(|event| record(&mut results, "desktop", send_desktop(event)));
    if !desktop_only && webhook.field("enabled").is_true() {
        let url = webhook_target().0;
        for event in events {
            let ok = url.as_deref().is_some_and(|url| send_webhook(url, webhook.field("format"), event));
            record(&mut results, "webhook", ok);
        }
    }
    results
}

/// Deliver events and report which channels newly failed.
pub fn deliver(events: &[Object], desktop_only: bool) -> io::Result<Object> {
    let settings = desktop_settings().field("notifications").as_object().cloned().unwrap_or_default();
    let results = if events.iter().any(|event| event.contains("_id")) {
        deliver_pending(events, &settings, desktop_only)?
    } else {
        let is_wanted =
            |event: &&Object| event.text("kind").is_some_and(|kind| KINDS.contains(&kind) && settings.field(kind).is_true());
        let wanted: Vec<&Object> = events.iter().filter(is_wanted).collect();
        if wanted.is_empty() || !settings.field("enabled").is_true() {
            return Ok(Object::new());
        }
        send_all(&wanted, settings.field("webhook"), desktop_only)
    };
    let failures = new_failures(&results).unwrap_or_else(|_| failed(&results));
    Ok(report(results, failures))
}

pub fn deliver_test(desktop_only: bool) -> Object {
    let event = obj! {
        "provider" => "AI Usage", "window" => "Test quota", "used_percent" => 70, "resets_at" => Value::Null, "kind" => "test",
    };
    let settings = desktop_settings();
    let results = send_all(&[&event], settings.field("notifications").field("webhook"), desktop_only);
    let failures = failed(&results);
    report(results, failures)
}

/// Deliver in the background, so a collector never waits for a slow webhook.
pub fn spawn_delivery(events: &[Object]) -> io::Result<()> {
    if events.is_empty() {
        return Ok(());
    }
    if crate::console::is_embedded() {
        let events = events.to_vec();
        std::thread::spawn(move || deliver(&events, false));
        return Ok(());
    }
    let mut command = Command::new(std::env::current_exe()?);
    command.args(["notify", "--deliver"]).stdin(Stdio::piped());
    let mut worker = crate::process::spawn_detached(&mut command)?;
    let mut input = worker.stdin.take().expect("stdin is piped");
    io::Write::write_all(&mut input, json::dumps(&events.to_vec().into()).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_private_destinations() {
        for url in [
            "https://example.com",
            "https://example.com:8443/a?b=c",
            "HTTPS://example.com/",
            "http://localhost:9/x",
            "https://[::1]/x",
        ] {
            assert!(is_valid_webhook(url), "{url}");
        }
        for url in [
            "",
            "http://example.com",
            "https://user@example.com",
            "https://",
            "https://example.com:0",
            "https://example.com:x",
            "https://a b",
            "https://example.com/#x",
            "ftp://example.com",
            "https://[nope]/",
        ] {
            assert!(!is_valid_webhook(url), "{url}");
        }
    }
}
