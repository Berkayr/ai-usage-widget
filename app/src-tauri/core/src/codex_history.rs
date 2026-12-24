//! Daily and hourly token totals from Codex session logs.
use crate::json::{self, Object, Value};
use crate::local_history::{files_below, matching_lines, window};
use crate::obj;
use crate::paths::{env, expand_user, user_home};
use crate::schema::sha256_hex;
use crate::time::{Day, Stamp};
use crate::value::uint64;
use std::collections::{BTreeMap, HashSet};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

/// Changes when the local time zone rules change. A hash, because a `TZ` path can be private.
pub fn local_timezone_key() -> String {
    let (label, rules) = match std::env::var_os("TZ") {
        Some(zone) => (&b"TZ\0"[..], zone.as_bytes().to_vec()),
        None => (&b"localtime\0"[..], std::fs::read("/etc/localtime").unwrap_or_default()),
    };
    sha256_hex(&[label, &rules].concat())
}

/// Copies of each session, the most complete first. A rollout can be archived or mirrored across homes.
fn session_files(cutoff: Stamp) -> Vec<Vec<PathBuf>> {
    let mut homes = vec![user_home().join(".codex")];
    if let Some(home) = env("CODEX_HOME").map(|home| expand_user(&home)).filter(|home| *home != homes[0]) {
        homes.insert(0, home);
    }
    let mut sessions: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for root in homes.iter().flat_map(|home| ["sessions", "archived_sessions"].map(|folder| home.join(folder))) {
        for path in files_below(&root, true, &|name| name.starts_with("rollout-") && name.ends_with(".jsonl")) {
            let Ok(info) = path.metadata() else { continue };
            if !info.is_file() || crate::local_history::modified(&info) < cutoff.epoch() {
                continue;
            }
            let rank = (info.len(), info.mtime(), info.mtime_nsec());
            sessions.entry(path.file_name().map(ToOwned::to_owned)).or_default().push((rank, path));
        }
    }
    let ranked = sessions.into_values().map(|mut copies| {
        copies.sort_by(|(a, _), (b, _)| b.cmp(a));
        copies.into_iter().map(|(_, path)| path).collect()
    });
    ranked.collect()
}

#[derive(Default)]
struct Rollout {
    previous_total: Option<u64>,
    last_only: HashSet<String>,
    events: Vec<(Stamp, u64)>,
}

impl Rollout {
    fn read_line(&mut self, line: &[u8], now: Stamp) -> Option<()> {
        let row = json::parse_bytes(line).ok()?;
        let payload = row.field("payload");
        if row.text("type") != Some("event_msg") || payload.text("type") != Some("token_count") {
            return None;
        }
        let info = payload.field("info").as_object()?;
        let stamp = Stamp::parse(row.text("timestamp")?)?.local().filter(|stamp| *stamp <= now)?;
        let count = |field| uint64(info.field(field).field("total_tokens"));
        let before = self.previous_total.unwrap_or(0);
        let tokens = if let Some(total) = count("total_token_usage") {
            // Rate-limit updates can repeat the same counters and last-turn usage.
            if self.previous_total.is_some_and(|previous| total <= previous) {
                return None;
            }
            self.previous_total = Some(total);
            total - before
        } else {
            let last = count("last_token_usage")?;
            if !self.last_only.insert(stamp.utc().iso()) {
                return None;
            }
            self.previous_total = Some(before.saturating_add(last));
            last
        };
        self.events.push((stamp, tokens));
        Some(())
    }
}

/// Events from the first copy that has any in the window.
fn session_events(copies: &[PathBuf], cutoff: Stamp, now: Stamp) -> Vec<(Stamp, u64)> {
    let read = |path: &PathBuf| {
        let mut rollout = Rollout::default();
        let _ = matching_lines(path, "\"token_count\"", |line| {
            let _ = rollout.read_line(line, now);
        });
        rollout.events.retain(|(stamp, _)| *stamp >= cutoff);
        rollout.events
    };
    copies.iter().map(read).find(|events| !events.is_empty()).unwrap_or_default()
}

pub fn codex_local_history() -> Option<Object> {
    let (now, cutoff) = window()?;
    let mut daily: BTreeMap<Day, i128> = BTreeMap::new();
    let mut hourly = vec![0i128; 24];
    for (stamp, tokens) in session_files(cutoff).iter().flat_map(|copies| session_events(copies, cutoff, now)) {
        *daily.entry(stamp.day()).or_default() += i128::from(tokens);
        if stamp.day() == now.day() {
            hourly[stamp.hour()] += i128::from(tokens);
        }
    }
    let hourly = daily.contains_key(&now.day()).then_some(hourly);
    let daily = daily.into_iter().map(|(day, tokens)| {
        Value::from(obj! { "date" => day.iso(), "tokens" => tokens, "source" => "local", "partial" => true })
    });
    Some(obj! {
        "computed_at" => now.iso(), "timezone_key" => local_timezone_key(),
        "daily" => daily.collect::<Vec<_>>(), "today_hourly" => hourly,
    })
}
