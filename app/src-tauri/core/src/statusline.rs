//! Local status output for Claude Code and terminals.
use crate::bar::{day_duration, is_hidden, pool_key, quota_percent, remaining, short_name, snapshot_is_old};
use crate::display_privacy::{private_snapshot, public_account};
use crate::forecast::calculate_forecast;
use crate::hooks::{Chain, MAX_HOOK_INPUT, claude_observation, claude_windows, run_chain, write_claude_observation};
use crate::json::{self, LONE_SURROGATE, Object, Value};
use crate::obj;
use crate::paths::{data_path, desktop_settings, read_object, read_store, setting_enabled};
use crate::process::{Chunk, Output};
use crate::quota_history::Sample;
use crate::samples::{date, read_samples};
use crate::time::Stamp;
use crate::value::{number, single_line, truthy};
use std::collections::HashMap;
use std::io::{self, Write};
use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthChar;

/// Segments in the order they are dropped when the line is too wide.
const DROP_ORDER: [&str; 7] = ["others", "model", "context", "pace", "weekly", "limit", "session"];
const FULL: [&str; 7] = ["model", "session", "limit", "pace", "weekly", "context", "others"];
const INPUT_TIMEOUT: Duration = Duration::from_millis(20);
const FALLBACK: &str = "AI Usage";
const BAD_CONFIG: &str = "!cfg";

fn preset_segments(preset: &str) -> Option<&'static [&'static str]> {
    match preset {
        "compact" => Some(&["session", "limit", "weekly"]),
        "full" | "two-line" => Some(&FULL),
        _ => None,
    }
}

/// Known segments without repetitions, or `None` when any is unknown.
pub fn parse_segments<'a>(segments: impl IntoIterator<Item = Option<&'a str>>) -> Option<Vec<&'static str>> {
    let mut result = Vec::new();
    for segment in segments {
        let known = DROP_ORDER.into_iter().find(|known| Some(*known) == segment)?;
        if !result.contains(&known) {
            result.push(known);
        }
    }
    (!result.is_empty()).then_some(result)
}

#[derive(Default)]
pub struct Options {
    pub preset: Option<String>,
    pub segments: Option<Vec<&'static str>>,
    pub no_color: bool,
    pub ascii: bool,
    pub width: Option<usize>,
}

struct Settings {
    preset: String,
    segments: Option<Vec<&'static str>>,
    color: bool,
    is_bad: bool,
}

fn settings() -> Settings {
    let read = || {
        let config = read_store(&data_path("statusline.json")).ok()?;
        let preset = config.get("preset").map_or(Some("compact"), Value::as_str)?;
        preset_segments(preset)?;
        let segments = match config.get("segments") {
            Some(value) => Some(parse_segments(value.as_array()?.iter().map(Value::as_str))?),
            None => None,
        };
        let color = match config.get("color") {
            None => true,
            Some(Value::Bool(color)) => *color,
            Some(_) => return None,
        };
        Some(Settings { preset: preset.to_owned(), segments, color, is_bad: false })
    };
    read().unwrap_or(Settings { preset: "compact".into(), segments: None, color: true, is_bad: true })
}

/// Input that arrives in time; a terminal or an open pipe must not delay the line.
fn read_input() -> Vec<u8> {
    let deadline = Instant::now() + INPUT_TIMEOUT;
    let mut stdin = Output::new(io::stdin());
    let mut raw = Vec::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match stdin.read(&mut buffer, deadline) {
            Ok(Chunk::Data(size)) if raw.len() + size <= MAX_HOOK_INPUT => raw.extend_from_slice(&buffer[..size]),
            Ok(Chunk::End) => return raw,
            _ => return Vec::new(),
        }
    }
}

pub(crate) fn read_snapshot(now: Stamp) -> Object {
    let mut snapshot = read_object(&data_path("snapshot.json")).unwrap_or_default();
    if snapshot_is_old(&snapshot, now) {
        // Hides forecasts, which only hold for readings that are still being refreshed.
        if let Some(Value::Array(providers)) = snapshot.get_mut("providers") {
            providers.iter_mut().filter_map(Value::as_object_mut).for_each(|provider| provider.set("stale", true));
        }
    }
    snapshot
}

/// Providers that are not disabled, with their identifiers.
pub(crate) fn active_providers(snapshot: &Object) -> impl Iterator<Item = (&str, &Object)> {
    let active = snapshot.field("providers").objects().filter(|provider| provider.text("state") != Some("DISABLED"));
    active.filter_map(|provider| Some((provider.text("id").filter(|id| !id.is_empty())?, provider)))
}

/// Whether the user hid this provider, or `provider~pool`, in the widget.
pub(crate) fn provider_hidden(settings: &Object, id: &str) -> bool {
    settings.field("hiddenProviders").as_array().is_some_and(|hidden| hidden.iter().any(|item| item.as_str() == Some(id)))
}

/// Whether the user hid this limit, its pool or its provider in the widget.
pub(crate) fn limit_hidden(settings: &Object, id: &str, row: &Object) -> bool {
    let key = pool_key(id, row);
    provider_hidden(settings, id)
        || provider_hidden(settings, &format!("{id}~{}", &key[id.len() + 1..]))
        || is_hidden(settings.field("limitVisibility"), &key)
}

fn default_windows(provider: &Object) -> impl Iterator<Item = &Object> {
    provider.field("windows").objects().filter(|window| !truthy(window.field("hidden_by_default")))
}

/// Mark what the user hid in the widget.
fn mark_hidden(snapshot: &mut Object, settings: &Object) {
    let Some(Value::Array(providers)) = snapshot.get_mut("providers") else { return };
    for provider in providers.iter_mut().filter_map(Value::as_object_mut) {
        let Some(id) = provider.text("id").map(str::to_owned) else { continue };
        provider.set("hidden", provider_hidden(settings, &id));
        if let Some(Value::Array(windows)) = provider.get_mut("windows") {
            for window in windows.iter_mut().filter_map(Value::as_object_mut) {
                let is_hidden = limit_hidden(settings, &id, window);
                window.set("hidden", is_hidden);
            }
        }
    }
}

pub(crate) fn used_percent(provider: &Object, window: &Object) -> Option<f64> {
    let is_readable = matches!(provider.text("state"), Some("OK" | "STALE" | "RATE_LIMITED"));
    number(window.field("used_percent")).filter(|used| is_readable && (0.0..=100.0).contains(used))
}

/// The window that stands for its provider: main pool first, then session, then weekly.
fn primary<'a>(windows: impl IntoIterator<Item = &'a Object>) -> Option<&'a Object> {
    let rank = |w: &&Object| {
        let kind = w.text("kind");
        (pool_key("", w) != "/main", kind != Some("session"), kind != Some("weekly"))
    };
    windows.into_iter().min_by_key(rank)
}

fn primary_measured<'a>(provider: &Object, windows: &[&'a Object]) -> Option<&'a Object> {
    primary(windows.iter().copied().filter(|window| used_percent(provider, window).is_some()))
}

fn short(id: &str) -> String {
    short_name(id).map_or_else(|| single_line(&id.into()).to_uppercase(), str::to_owned)
}

/// Usage as displayed: a window past its reset is an estimated zero.
#[derive(Clone, Copy, Default)]
pub(crate) struct Usage {
    pub used: Option<f64>,
    pub estimated: bool,
    rolled: bool,
}

impl Usage {
    pub fn text(self) -> String {
        quota_percent(self.used, self.estimated)
    }
    fn json(self) -> Value {
        if self.rolled { 0.into() } else { self.used.into() }
    }
}

pub(crate) fn window_usage(provider: &Object, window: &Object, now: Stamp) -> Usage {
    let used = used_percent(provider, window);
    if used.is_some() && date(window.field("resets_at")).is_some_and(|reset| reset <= now) {
        return Usage { used: Some(0.0), estimated: true, rolled: true };
    }
    Usage { used, estimated: truthy(window.field("estimated")), rolled: false }
}

fn limit_label(window: &Object) -> String {
    let named = |values: [&Value; 3]| values.map(single_line).into_iter().find(|text| !text.is_empty()).unwrap_or_default();
    let pool = window.field("pool");
    if pool.as_object().is_some() && pool_key("", window) != "/main" {
        return named([pool.field("label"), pool.field("id"), &Value::Null]);
    }
    match window.text("kind") {
        Some("session") => String::new(),
        Some("weekly") => "W".into(),
        _ => named([window.field("label"), window.field("kind"), window.field("id")]),
    }
}

pub(crate) fn limit_minutes(forecast: Option<&Object>, now: Stamp) -> Option<i64> {
    let forecast = forecast.filter(|forecast| matches!(forecast.field("will_last"), Value::Bool(false)))?;
    let whole = |minutes: f64| minutes.round_ties_even() as i64;
    match date(forecast.field("exhausts_at")) {
        Some(exhausts) => Some(whole(exhausts.since(now) / 60.0).max(0)),
        None => number(forecast.field("minutes_to_limit")).filter(|minutes| *minutes >= 0.0).map(whole),
    }
}

pub(crate) fn duration(minutes: i64) -> String {
    match (minutes / 60, minutes % 60) {
        _ if minutes >= 1440 => format!("~{}", day_duration(minutes)),
        (0, minutes) => format!("~{minutes}m"),
        (hours, minutes) => format!("~{hours}h{minutes:02}m"),
    }
}

/// The snapshot's forecast, which expires ten minutes after the reading behind it.
pub(crate) fn stored_forecast<'a>(provider: &Object, window: &'a Object, now: Stamp) -> Option<&'a Object> {
    let forecast = window.field("forecast").as_object()?;
    let is_current = provider.text("state") == Some("OK")
        && !truthy(provider.field("stale"))
        && date(window.field("resets_at")).is_some_and(|reset| reset > now)
        && used_percent(provider, window).is_some_and(|used| used > 0.0 && used < 100.0);
    let stamps = [
        forecast.field("computed_at"),
        window.field("captured_at"),
        provider.field("captured_at"),
        provider.field("last_success_at"),
    ];
    let measured = stamps.into_iter().find(|stamp| !stamp.is_null());
    let is_fresh = |stamp: &Value| date(stamp).is_some_and(|stamp| (0.0..=600.0).contains(&now.since(stamp)));
    (is_current && measured.is_none_or(is_fresh)).then_some(forecast)
}

/// `quotacore status`: a line for prompts, or every window as JSON.
pub fn render_status(as_json: bool) -> String {
    let now = Stamp::now();
    let settings = desktop_settings();
    let hide_account = setting_enabled(&settings, "privacy", "hide_account");
    let mut snapshot = read_snapshot(now);
    // Choices are stored under real names, so they are matched before names are hidden.
    mark_hidden(&mut snapshot, &settings);
    if hide_account {
        snapshot = private_snapshot(&snapshot, false);
    }
    let (mut rows, mut pieces) = (Vec::new(), Vec::new());
    let empty = Object::new();
    for (id, provider) in active_providers(&snapshot) {
        let is_hidden = |row: &Object| row.field("hidden").is_true();
        let windows: Vec<&Object> = default_windows(provider).collect();
        let account = public_account(provider);
        // Scripts keep every row and can skip the marked ones; only the line leaves them out.
        for window in &windows {
            let mut row = obj! {
                "provider" => id, "window" => window.field("id"), "used" => window_usage(provider, window, now).json(),
                "resets_at" => window.field("resets_at"), "forecast" => stored_forecast(provider, window, now).cloned(),
            };
            if hide_account || account.is_some() {
                row.set("account", account.clone());
            }
            if is_hidden(window) {
                row.set("hidden", true);
            }
            rows.push(row);
        }
        let shown: Vec<&Object> = windows.iter().copied().filter(|window| !is_hidden(window)).collect();
        if is_hidden(provider) || shown.is_empty() && !windows.is_empty() {
            continue;
        }
        let main = primary_measured(provider, &shown).unwrap_or(&empty);
        let usage = window_usage(provider, main, now);
        let minutes = limit_minutes(stored_forecast(provider, main, now), now);
        let label = if minutes.is_some() { limit_label(main) } else { String::new() };
        let parts = [short(id), label, usage.text(), minutes.map(duration).unwrap_or_default()];
        pieces.push(parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" "));
    }
    if as_json {
        json::compact(&rows.into(), true)
    } else if pieces.is_empty() {
        FALLBACK.into()
    } else {
        pieces.join(" │ ")
    }
}

/// A segment's text, with the usage that decides its color.
#[derive(Clone)]
struct Segment {
    text: String,
    used: Option<f64>,
}

fn plain_segment(text: String) -> Segment {
    Segment { text, used: None }
}

#[derive(Default)]
struct Segments {
    values: HashMap<&'static str, Segment>,
    /// The window the limit estimate belongs to, when it has to be shown next to it.
    attached: Option<(&'static str, String)>,
}

struct Context<'a> {
    now: Stamp,
    samples: Option<&'a [Sample]>,
    ascii: bool,
    hide_account: bool,
}

struct Period {
    kind: &'static str,
    label: String,
    forecast: Option<Object>,
}

fn claude_segments(provider: &Object, windows: &[&Object], live: &[Object], context: &Context) -> Segments {
    let Context { now, samples, ascii, hide_account } = *context;
    let mut segments = Segments::default();
    let live_source = obj! { "id" => "claude", "state" => "OK" };
    let mut periods: Vec<Period> = Vec::new();
    for (kind, prefix) in [("session", "CL"), ("weekly", "W")] {
        let reported = live.iter().find(|window| window.text("kind") == Some(kind));
        let source = if reported.is_some() { &live_source } else { provider };
        let of_kind: Vec<&Object> = windows.iter().copied().filter(|w| w.text("kind") == Some(kind)).collect();
        let Some(window) = reported.or_else(|| primary_measured(provider, &of_kind)) else { continue };
        let usage = window_usage(source, window, now);
        if usage.used.is_none() {
            continue;
        }
        let label = match kind {
            _ if !hide_account => limit_label(window),
            _ if pool_key("", window) != "/main" => "Quota pool".into(),
            "weekly" => "W".into(),
            _ => String::new(),
        };
        let prefix = match kind {
            _ if label.is_empty() => prefix.to_owned(),
            "session" => format!("CL {label}"),
            _ => label.clone(),
        };
        let reset = window.field("resets_at");
        let countdown = (kind == "session" && date(reset).is_some()).then(|| format!(" {}", remaining(reset, now)));
        let text = format!("{prefix} {}{}", usage.text(), countdown.unwrap_or_default());
        segments.values.insert(kind, Segment { text, used: usage.used });
        let computed = samples.and_then(|samples| calculate_forecast(source, window, now, samples));
        let stored = || stored_forecast(source, window, now).filter(|_| reported.is_none() && samples.is_some());
        periods.push(Period { kind, label, forecast: computed.or_else(|| stored().cloned()) });
    }
    let limits = periods.iter().filter_map(|period| Some((limit_minutes(period.forecast.as_ref(), now)?, period)));
    if let Some((minutes, period)) = limits.min_by_key(|(minutes, _)| *minutes) {
        let left = duration(minutes);
        if period.label.is_empty() {
            segments.values.insert("limit", plain_segment(left));
        } else {
            segments.values.insert("limit", plain_segment(format!("{} {left}", period.label)));
            segments.attached = Some((period.kind, left));
        }
    }
    let delta = periods.iter().find_map(|period| period.forecast.as_ref()).and_then(|f| number(f.field("pace_delta")));
    if let Some(delta) = delta.filter(|delta| delta.round_ties_even() != 0.0) {
        let arrow = match (ascii, delta > 0.0) {
            (true, true) => "+",
            (true, false) => "-",
            (false, true) => "⇡",
            (false, false) => "⇣",
        };
        segments.values.insert("pace", plain_segment(format!("{arrow}{:.0}%", delta.abs())));
    }
    segments
}

pub(crate) fn percent_color(text: &str, used: Option<f64>, color: bool) -> String {
    match used.filter(|_| color) {
        None => text.to_owned(),
        Some(used) => {
            let code = if used >= 80.0 {
                31
            } else if used >= 50.0 {
                33
            } else {
                32
            };
            format!("\x1b[{code}m{text}\x1b[0m")
        }
    }
}

/// Terminal columns the text takes.
pub(crate) fn cells(text: &str) -> usize {
    text.chars().map(|c| c.width().unwrap_or(1)).sum()
}

type Texts = HashMap<&'static str, String>;

struct Layout<'a> {
    separator: &'a str,
    attached: Option<&'a (&'static str, String)>,
    plain: &'a Texts,
}

impl Layout<'_> {
    fn join(&self, line: &[&'static str], texts: &Texts) -> String {
        let mut pieces: Vec<String> = Vec::new();
        for (index, key) in line.iter().enumerate() {
            let attached = self.attached.filter(|(kind, _)| *key == "limit" && index > 0 && line[index - 1] == *kind);
            match (attached, pieces.last_mut()) {
                (Some((_, duration)), Some(last)) => *last += &format!(" {duration}"),
                _ => pieces.push(texts.get(key).unwrap_or(&self.plain[key]).clone()),
            }
        }
        pieces.join(self.separator)
    }

    fn lines(&self, mut keys: Vec<&'static str>, two_lines: bool) -> Vec<Vec<&'static str>> {
        let attached_to = self.attached.map(|(kind, _)| *kind);
        if let (Some(at), Some(_)) = (keys.iter().position(|key| *key == "limit"), attached_to)
            && keys.iter().any(|key| Some(*key) == attached_to)
        {
            keys.remove(at);
            let after = keys.iter().position(|key| Some(*key) == attached_to).map_or(0, |index| index + 1);
            keys.insert(after, "limit");
        }
        let mut lines = vec![keys];
        if two_lines {
            let is_first = |key: &&str| match *key {
                "limit" => attached_to != Some("weekly"),
                key => matches!(key, "model" | "session" | "pace"),
            };
            let (first, second) = lines.remove(0).into_iter().partition(is_first);
            lines = vec![first, second];
        }
        lines
    }

    fn render(&self, mut lines: Vec<Vec<&'static str>>, width: usize, styled: &Texts, bad_config: bool) -> String {
        for line in lines.iter_mut().filter(|_| width > 0) {
            for key in DROP_ORDER {
                if cells(&self.join(line, self.plain)) <= width {
                    break;
                }
                line.retain(|item| *item != key);
            }
        }
        if let (true, Some(last)) = (bad_config, lines.last_mut()) {
            // The warning only takes space that the quota data left over.
            last.push(BAD_CONFIG);
            if width > 0 && cells(&self.join(last, self.plain)) > width {
                last.pop();
            }
        }
        let shown = lines.iter().filter(|line| !line.is_empty());
        shown.map(|line| self.join(line, styled)).collect::<Vec<_>>().join("\n")
    }
}

fn other_providers(providers: &[(&str, &Object, Vec<&Object>)], now: Stamp, hide_account: bool) -> Vec<Segment> {
    let mut others = Vec::new();
    for (id, provider, windows) in providers.iter().filter(|(id, ..)| *id != "claude") {
        let Some(window) = primary_measured(provider, windows) else { continue };
        let usage = window_usage(provider, window, now);
        let is_known = crate::providers::find(id).is_some();
        let name = if hide_account && !is_known { "Provider".into() } else { short(id) };
        others.push(Segment { text: format!("{name} {}", usage.text()), used: usage.used });
    }
    others
}

fn render(payload: &Value, observation: Option<&Object>, now: Stamp, samples: Option<&[Sample]>, options: &Options) -> String {
    let settings = settings();
    let preset = options.preset.clone().unwrap_or(settings.preset);
    let segments = options.segments.clone().or(settings.segments);
    let segments = segments.unwrap_or_else(|| preset_segments(&preset).unwrap_or_default().to_vec());
    let color = settings.color && !options.no_color && std::env::var_os("NO_COLOR").is_none();
    let desktop = desktop_settings();
    let hide_account = setting_enabled(&desktop, "privacy", "hide_account");
    let snapshot = read_snapshot(now);
    let shown = |id: &str, window: &Object| !limit_hidden(&desktop, id, window);
    let shown_windows = |id: &str, provider| default_windows(provider).filter(|window| shown(id, window)).collect();
    let providers: Vec<(&str, &Object, Vec<&Object>)> =
        active_providers(&snapshot).map(|(id, provider)| (id, provider, shown_windows(id, provider))).collect();
    let empty = Object::new();
    let claude = providers.iter().find(|(id, ..)| *id == "claude");
    let (claude, windows) = claude.map_or((&empty, &[][..]), |(_, provider, windows)| (*provider, windows.as_slice()));
    let context = Context { now, samples, ascii: options.ascii, hide_account };
    let mut live = observation.map(claude_windows).unwrap_or_default();
    live.retain(|window| shown("claude", window));
    let Segments { mut values, attached } = claude_segments(claude, windows, &live, &context);

    let model = payload.field("model");
    let names = [model.field("display_name"), model.field("id")].map(single_line);
    if let Some(name) = names.into_iter().find(|name| !name.is_empty() && !hide_account) {
        values.insert("model", plain_segment(name));
    }
    let used = number(payload.field("context_window").field("used_percentage"));
    if let Some(used) = used.filter(|used| (0.0..=100.0).contains(used)) {
        values.insert("context", Segment { text: format!("Ctx {used:.0}%"), used: Some(used) });
    }
    let mut plain: Texts = values.iter().map(|(key, segment)| (*key, segment.text.clone())).collect();
    let paint = |segment: &Segment| percent_color(&segment.text, segment.used, color);
    let mut styled: Texts = values.iter().map(|(key, segment)| (*key, paint(segment))).collect();
    let others = other_providers(&providers, now, hide_account);
    if !others.is_empty() {
        let join = |texts: Vec<String>| texts.join(" / ");
        plain.insert("others", join(others.iter().map(|segment| segment.text.clone()).collect()));
        styled.insert("others", join(others.iter().map(paint).collect()));
    }
    plain.insert(BAD_CONFIG, BAD_CONFIG.into());
    let columns = || std::env::var("COLUMNS").ok().and_then(|value| value.trim().parse().ok());
    let width = options.width.or_else(columns).unwrap_or(0);
    let separator = if options.ascii { " | " } else { " · " };
    let layout = Layout { separator, attached: attached.as_ref(), plain: &plain };
    let keys = segments.into_iter().filter(|key| plain.contains_key(key)).collect();
    let lines = layout.lines(keys, preset == "two-line");
    let text = layout.render(lines, width, &styled, settings.is_bad);
    if text.is_empty() { FALLBACK.chars().take(if width > 0 { width } else { usize::MAX }).collect() } else { text }
}

fn status_text(raw: &[u8], options: &Options) -> io::Result<String> {
    let payload = json::parse_bytes(raw).unwrap_or_default();
    let observation = claude_observation(&payload);
    let (now, samples) = match &observation {
        Some(observation) => {
            let samples = write_claude_observation(observation)?;
            (number(observation.field("epoch")).and_then(Stamp::from_epoch).unwrap_or_else(Stamp::now), samples)
        }
        None => {
            let now = Stamp::now();
            (now, read_samples(now))
        }
    };
    Ok(render(&payload, observation.as_ref(), now, samples.as_deref(), options))
}

/// Print the status line; it stays available when a chained command fails.
pub fn run_statusline(chain: Option<&Chain>, options: &Options) -> i32 {
    let raw = read_input();
    let line = status_text(&raw, options).ok().filter(|line| !line.contains(LONE_SURROGATE));
    let mut stdout = io::stdout().lock();
    if let Some(Ok((_, mut output))) = chain.map(|chain| run_chain(chain, &raw)) {
        if !output.is_empty() && !output.ends_with(b"\n") {
            output.push(b'\n');
        }
        let _ = stdout.write_all(&output);
    }
    let _ = writeln!(stdout, "{}", line.as_deref().unwrap_or(FALLBACK));
    0
}
