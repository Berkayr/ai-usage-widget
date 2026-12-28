//! Statusline hooks: store the quota readings a CLI passes along, then run an optional next command.
use crate::json::{self, Object, Value};
use crate::obj;
use crate::paths::{atomic_json, data_path, lock, read_store};
use crate::process::{Chunk, Output};
use crate::providers::{
    MAX_OBSERVATION_AGE, gemini_snapshot_path as snapshot_path, gemini_windows as windows_from_usage,
    write_gemini_snapshot as write_snapshot,
};
use crate::quota_history::Sample;
use crate::samples::append_observations;
use crate::schema::{canonical_window_id, instant, iso_now, timestamp};
use crate::time::{Stamp, epoch_now};
use crate::value::{number, plain_number};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const MAX_HOOK_INPUT: usize = 1024 * 1024;
const MAX_CHAIN_OUTPUT: usize = 64 * 1024;
const CHAIN_TIMEOUT: Duration = Duration::from_secs(5);
const RESET_JITTER: f64 = 60.0;
const GRACE: Duration = Duration::from_millis(500);

/// The quota readings in Claude Code's statusline input.
pub fn claude_observation(payload: &Value) -> Option<Object> {
    let limits = payload.field("rate_limits").as_object()?;
    let mut output = obj! { "epoch" => epoch_now() };
    for (source, target) in [("five_hour", "five"), ("seven_day", "seven")] {
        let value = limits.field(source);
        let Some(used) = plain_number(value.field("used_percentage")).filter(|used| (0.0..=100.0).contains(used)) else {
            continue;
        };
        output.set(target, used);
        let reset = value.field("resets_at");
        if let Some(epoch) = plain_number(reset).filter(|_| timestamp(reset).is_some()) {
            output.set(&format!("{target}_reset"), epoch);
        }
    }
    (output.len() > 1).then_some(output)
}

pub fn claude_windows(observation: &Object) -> Vec<Object> {
    let window = |(key, kind): (&str, &str)| {
        let reset = timestamp(observation.field(&format!("{key}_reset")));
        let used = observation.get(key)?;
        Some(obj! { "id" => key, "kind" => kind, "used_percent" => used, "resets_at" => reset })
    };
    [("five", "session"), ("seven", "weekly")].into_iter().filter_map(window).collect()
}

/// What to store: nothing for an idle session that still repeats limits measured before the held ones.
fn accepted_claude_reading(result: &Object, held: &Object) -> Option<Object> {
    let now = number(result.field("epoch")).unwrap_or_default();
    // A reading the collector no longer accepts protects nothing.
    let Some(seen) = number(held.field("epoch")).filter(|seen| (0.0..=MAX_OBSERVATION_AGE).contains(&(now - seen))) else {
        return Some(result.clone());
    };
    let (mut older, mut lower) = (false, Vec::new());
    for key in ["five", "seven"] {
        let reset_key = format!("{key}_reset");
        let (Some(used), Some(reset)) = (number(held.field(key)), number(held.field(&reset_key))) else { continue };
        if reset <= now {
            continue;
        }
        let Some(reported) = number(result.field(key)) else {
            older = true;
            continue;
        };
        let moved = number(result.field(&reset_key)).map_or(0.0, |new| new - reset);
        if moved > RESET_JITTER {
            return Some(result.clone());
        }
        if moved < -RESET_JITTER {
            older = true;
        } else if reported < used {
            lower.push((key, used));
        }
    }
    let since = number(held.field("unchanged_since")).filter(|since| *since != 0.0).unwrap_or(seen);
    let dropped = dropped_windows(&lower, since);
    if older || !lower.is_empty() && dropped.is_empty() {
        return None;
    }
    let mut accepted = result.clone();
    // A confirmed drop of one window says nothing about the other.
    for (key, _) in lower.iter().filter(|(key, _)| !dropped.contains(key)) {
        for name in [key.to_string(), format!("{key}_reset")] {
            accepted.set(&name, held.field(&name).clone());
        }
    }
    Some(accepted)
}

/// The windows for which the usage API reported less after the held reading appeared.
fn dropped_windows(windows: &[(&'static str, f64)], since: f64) -> Vec<&'static str> {
    let snapshot = read_store(&data_path("snapshot.json")).unwrap_or_default();
    let Some(live) = snapshot.field("providers").objects().find(|provider| provider.text("id") == Some("claude")) else {
        return Vec::new();
    };
    let is_newer = instant(live.field("captured_at")).is_some_and(|captured| captured.epoch() > since);
    if live.text("source") != Some("oauth-usage") || !is_newer {
        return Vec::new();
    }
    // The API keeps decimals that the status line rounds.
    let is_dropped = |(key, used): &&(&str, f64)| {
        let matches = |row: &&Object| row.text("id").is_some_and(|id| canonical_window_id("claude", id) == *key);
        let measured = live.field("windows").objects().rfind(matches);
        measured.and_then(|row| number(row.field("used_percent"))).is_some_and(|measured| measured <= used - 1.0)
    };
    windows.iter().filter(is_dropped).map(|(key, _)| *key).collect()
}

/// Store an observation unless a newer one exists; returns the recent samples.
pub fn write_claude_observation(result: &Object) -> io::Result<Option<Vec<Sample>>> {
    let path = data_path("claude-observation.json");
    let _lock = lock(&path)?;
    let held = match read_store(&path) {
        Err(error) if error.kind() == ErrorKind::InvalidData => Object::new(),
        result => result?,
    };
    let previous = number(held.field("epoch"));
    let epoch = number(result.field("epoch")).unwrap_or_default();
    if previous.is_some_and(|previous| epoch < previous && previous <= epoch_now()) {
        return Ok(None);
    }
    let Some(result) = &accepted_claude_reading(result, &held) else { return Ok(None) };
    let mut stored = result.clone();
    if let Some(previous) = previous.filter(|_| claude_windows(result) == claude_windows(&held)) {
        let since = number(held.field("unchanged_since")).filter(|since| *since != 0.0).unwrap_or(previous);
        stored.set("unchanged_since", since);
    }
    atomic_json(&path, &stored.into())?;
    let provider = obj! {
        "id" => "claude", "state" => "OK", "captured_at" => timestamp(result.field("epoch")),
        "windows" => claude_windows(result),
    };
    let now = Stamp::from_epoch(epoch).unwrap_or_else(Stamp::now);
    Ok(append_observations(&vec![provider].into(), now).0)
}

fn usage(groups: Vec<Object>, plan: &Value) -> (Vec<Object>, Option<String>) {
    let data = obj! { "groups" => groups, "plan_tier" => plan };
    windows_from_usage(&obj! { "command" => obj! { "data" => data } }.into())
}

/// Older statusline payloads list buckets by name instead of by group.
fn legacy_usage(quota: &Object, plan: &Value) -> (Vec<Object>, Option<String>) {
    let mut buckets = Object::new();
    for (key, value) in quota.iter() {
        let mut bucket = obj! { "id" => key };
        value.as_object().into_iter().flat_map(Object::iter).for_each(|(name, item)| bucket.set(name, item));
        buckets.set(key, bucket);
    }
    let mut groups = Vec::new();
    for (prefix, name) in [("gemini", "Gemini Models"), ("3p", "Claude and GPT models")] {
        let mut group = Vec::new();
        for duration in ["weekly", "5h"] {
            let key = format!("{prefix}-{duration}");
            let inferred = buckets.field(&key).as_object().is_some_and(|bucket| !bucket.contains("window"));
            if let Some(Value::Object(bucket)) = inferred.then(|| buckets.remove(&key)).flatten() {
                group.push(bucket.with("window", duration));
            }
        }
        if !group.is_empty() {
            groups.push(obj! { "name" => name, "buckets" => group });
        }
    }
    let legacy = obj! { "buckets" => buckets.values().cloned().collect::<Vec<_>>() };
    let has_gemini = groups.first().is_some_and(|group| group.text("name") == Some("Gemini Models"));
    if buckets.is_empty() {
        return usage(groups, plan);
    }
    if !has_gemini {
        groups.insert(0, legacy);
        return usage(groups, plan);
    }
    let (mut windows, plan) = usage(groups, plan);
    // Preserve legacy labels and duration inference alongside the named pools.
    windows.extend(usage(vec![legacy], &Value::Null).0);
    (windows, plan)
}

fn agy_observation(payload: &Value) -> Option<Object> {
    let checked_at = iso_now();
    let (mut windows, mut plan) = windows_from_usage(payload);
    if let (true, Value::Object(quota)) = (windows.is_empty(), payload.field("quota")) {
        (windows, plan) = legacy_usage(quota, payload.field("plan_tier"));
    }
    (!windows.is_empty()).then(|| obj! { "checked_at" => checked_at, "plan" => plan, "windows" => windows })
}

/// The command that receives the same input after a hook or status line.
#[derive(Clone, Debug)]
pub enum Chain {
    Command(Vec<String>),
    /// An explicitly trusted shell command.
    Shell(String),
}

/// Read until the command ends; both the output size and the time are bounded.
fn drain(child: &mut std::process::Child, output: &mut Output) -> io::Result<(i32, Vec<u8>)> {
    let started = Instant::now();
    let mut result = Vec::new();
    let mut buffer = [0; 4096];
    let mut exit: Option<(i32, Instant)> = None;
    let mut is_open = true;
    loop {
        let now = Instant::now();
        if is_open {
            match output.read(&mut buffer, now + Duration::from_millis(20))? {
                Chunk::Data(size) if result.len() + size > MAX_CHAIN_OUTPUT => return Ok((125, Vec::new())),
                Chunk::Data(size) => result.extend_from_slice(&buffer[..size]),
                Chunk::End => is_open = false,
                Chunk::Timeout => {}
            }
        } else if exit.is_none() {
            std::thread::sleep(Duration::from_millis(1));
        }
        if exit.is_none() {
            exit = crate::process::exit_code(child)?.map(|code| (code, Instant::now()));
        }
        match exit {
            Some((code, _)) if !is_open => return Ok((code, result)),
            // A background process kept the output open.
            Some((_, at)) if at.elapsed() > GRACE => return Ok((124, Vec::new())),
            None if started.elapsed() > CHAIN_TIMEOUT => return Ok((124, Vec::new())),
            _ => {}
        }
    }
}

/// Run the chained command with the raw input; returns its exit code and output.
pub fn run_chain(chain: &Chain, raw: &[u8]) -> io::Result<(i32, Vec<u8>)> {
    let mut command = match chain {
        Chain::Command(arguments) => {
            let mut command = Command::new(&arguments[0]);
            command.args(&arguments[1..]);
            command
        }
        Chain::Shell(script) => {
            let mut command = Command::new("/bin/sh");
            command.arg("-c").arg(script);
            command
        }
    };
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).process_group(0);
    let mut child = command.spawn()?;
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let mut output = Output::new(child.stdout.take().expect("stdout is piped"));
    let raw = raw.to_owned();
    // The command may ignore its input, so a full pipe must not block the reader.
    let writer = std::thread::spawn(move || drop(stdin.write_all(&raw)));
    let mut result = drain(&mut child, &mut output);
    let waiting = Instant::now();
    while result.is_ok() && !writer.is_finished() {
        if waiting.elapsed() > GRACE {
            result = Ok((124, Vec::new()));
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    // Also clean up processes left behind by a successful command.
    if let Some(group) = rustix::process::Pid::from_raw(child.id() as i32) {
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    }
    let _ = child.wait();
    result
}

fn store_reading(provider: &str, raw: &[u8]) {
    let Ok(payload) = json::parse_bytes(raw) else { return };
    // A hook must never fail the CLI that runs it.
    if provider == "claude" {
        if let Some(observation) = claude_observation(&payload) {
            let _ = write_claude_observation(&observation);
        }
    } else if let Some(observation) = agy_observation(&payload) {
        let _ = write_snapshot(&snapshot_path(), observation);
    }
}

pub fn run_hook(provider: &str, chain: Option<Chain>) -> i32 {
    let mut raw = Vec::new();
    match io::stdin().lock().take(MAX_HOOK_INPUT as u64 + 1).read_to_end(&mut raw) {
        Ok(size) if size > MAX_HOOK_INPUT => return 125,
        Ok(_) => store_reading(provider, &raw),
        Err(_) => raw.clear(),
    }
    let Some(chain) = chain else { return 0 };
    let Ok((code, output)) = run_chain(&chain, &raw) else { return 0 };
    let mut stdout = io::stdout().lock();
    match stdout.write_all(&output).and_then(|()| stdout.flush()) {
        Ok(()) => code,
        Err(_) => 0,
    }
}
