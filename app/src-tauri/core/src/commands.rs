//! What each command does with its parsed options.
use crate::collector::{self, Error};
use crate::config;
use crate::hooks::{Chain, run_hook};
use crate::json::{self, LONE_SURROGATE, Object, Value};
use crate::options::{Args, Stop, check_choice, check_provider, mistake};
use crate::paths::{data_path, describe_error, update_secret};
use crate::providers::{KEYED, PROVIDERS};
use crate::quota_history::{self, Daily, Format, export_history, local_day, summaries};
use crate::samples::{SAMPLE_FILE, read_daily_quota};
use crate::statusline::{self, parse_segments, render_status, run_statusline};
use crate::time::{Day, Stamp};
use crate::value::{grouped, number, strip, truthy};
use crate::{bar, console, local_history, notification_delivery, notifications, obj, pace, panel, queue, quote, service_status};
use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const SWITCH: [&str; 2] = ["on", "off"];

/// Why a command ended early.
pub enum Exit {
    Stop(Stop),
    Failure(Error),
    Code(i32),
}

impl From<Stop> for Exit {
    fn from(stop: Stop) -> Self {
        Self::Stop(stop)
    }
}
impl<E: Into<Error>> From<E> for Exit {
    fn from(error: E) -> Self {
        Self::Failure(error.into())
    }
}

pub type Outcome = Result<i32, Exit>;

/// Print a line; text that cannot be written as UTF-8 is an error, a closed pipe is not.
pub fn say(text: &str) -> Outcome {
    if text.contains(LONE_SURROGATE) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Text is not valid Unicode").into());
    }
    console::print(format!("{text}\n").as_bytes());
    Ok(0)
}

fn say_json(value: impl Into<Value>) -> Outcome {
    say(&json::pretty(&value.into()))
}

fn chain(args: &Args) -> Result<Option<Chain>, Stop> {
    if let Some(script) = args.text("--chain-shell") {
        return Ok(Some(Chain::Shell(script.to_owned())));
    }
    let Some(text) = args.text("--chain-cmd").or_else(|| args.text("--chain")) else { return Ok(None) };
    let command = json::parse(text).unwrap_or_default();
    let parts = command.as_array().unwrap_or_default().iter();
    let parts: Option<Vec<String>> = parts.map(|part| part.as_str().filter(|p| !p.is_empty()).map(str::to_owned)).collect();
    match parts.filter(|parts| !parts.is_empty()) {
        Some(parts) => Ok(Some(Chain::Command(parts))),
        None => mistake("--chain-cmd requires a nonempty JSON array of strings"),
    }
}

fn positive_width(args: &Args) -> Result<Option<usize>, Stop> {
    match args.number("--width") {
        Some(width) if width < 1 => mistake("--width must be positive"),
        width => Ok(width.map(|width| width as usize)),
    }
}

pub fn run_bar(args: &Args) -> Outcome {
    let mut providers: Option<Vec<String>> = None;
    if let Some(text) = args.text("--providers") {
        let mut ids: Vec<String> = Vec::new();
        for id in text.split(',').map(strip).filter(|id| !id.is_empty()) {
            if !ids.iter().any(|known| known == id) {
                ids.push(id.to_owned());
            }
        }
        if ids.is_empty() || ids.iter().any(|id| crate::providers::find(id).is_none()) {
            return Ok(mistake("--providers must be a comma-separated list of known provider IDs")?);
        }
        providers = Some(ids);
    }
    say(&bar::render(args.text("--format").unwrap_or("plain"), providers, args.text("--window").unwrap_or("session")))
}

pub fn run_status_line(args: &Args) -> Outcome {
    let width = positive_width(args)?;
    let segments = match args.text("--segments") {
        Some(text) => match parse_segments(text.split(',').map(|part| Some(strip(part)))) {
            None => return Ok(mistake("unknown or empty segment list")?),
            segments => segments,
        },
        None => None,
    };
    let options = statusline::Options {
        preset: args.text("--preset").map(str::to_owned),
        segments,
        no_color: args.has("--no-color"),
        ascii: args.has("--ascii"),
        width,
    };
    Ok(run_statusline(chain(args)?.as_ref(), &options))
}

pub fn run_status(args: &Args) -> Outcome {
    let options = panel::Options { no_color: args.has("--no-color"), ascii: args.has("--ascii"), width: positive_width(args)? };
    match args.number("--watch") {
        Some(..1) => Ok(mistake("--watch must be positive")?),
        Some(_) if args.has("--line") || args.has("--json") => Ok(mistake("--watch cannot be combined with --line or --json")?),
        Some(interval) => Ok(panel::watch_panel(interval, options)),
        None if args.has("--panel") => Ok(panel::print_panel(options)),
        None => say(&render_status(args.has("--json"))),
    }
}

pub fn run_quote(args: &Args) -> Outcome {
    let result = quote::daily_quote(args.text("--mode").unwrap_or("qotd"))?;
    if args.has("--json") {
        return say(&json::dumps(&result.into()));
    }
    let card = |card: &Object| {
        let text = |key: &str| card.text(key).unwrap_or_default();
        format!("{} — {}\n{}\n{} · {}", text("quote"), text("author"), text("reason"), text("source_url"), text("license"))
    };
    let cards: Vec<String> = result.field("cards").objects().map(card).collect();
    say(if cards.is_empty() { result.text("status").unwrap_or_default().to_owned() } else { cards.join("\n\n") }.as_str())
}

pub fn run_snapshot(_: &Args) -> Outcome {
    let result = collector::collect(&HashSet::new())?;
    say_json(collector::printable(result.clone()))?;
    service_status::schedule(result.field("providers"));
    Ok(0)
}

pub fn run_write(args: &Args) -> Outcome {
    if args.has("--notification-batch") {
        let refresh = collector::refresh(&HashSet::new())?;
        service_status::schedule(refresh.snapshot.field("providers"));
        return say(&json::line(&refresh.events.into()));
    }
    let snapshot = collector::write_snapshot(&HashSet::new())?;
    if args.has("--print") { say_json(collector::printable(snapshot)) } else { Ok(0) }
}

fn token_history(args: &Args) -> Outcome {
    let is_gemini = match args.text("--provider") {
        None | Some("claude") => false,
        Some("gemini") => true,
        Some(_) => return Ok(mistake("local token history is available for claude and gemini")?),
    };
    let result = if is_gemini { local_history::gemini_history() } else { local_history::claude_history() };
    if args.has("--json") {
        return say_json(result);
    }
    let days = local_history::HISTORY_DAYS;
    let Some(result) = result else {
        let name = if is_gemini { "Antigravity CLI" } else { "Claude Code" };
        return say(&format!("No {name} usage found in the last {days} days."));
    };
    let tokens = |row: &Value| grouped(crate::value::integer(row.field("tokens")).unwrap_or_default());
    let is_partial = |row: &Value| truthy(row.field("unpriced_tokens"));
    let totals = result.field("totals");
    let price = match number(totals.field("cost")) {
        Some(cost) if is_partial(totals) => format!("; API price equivalent: ${cost:.2} (priced tokens only)"),
        Some(cost) => format!("; API price equivalent: ${cost:.2}"),
        None if is_gemini => String::new(),
        None => "; API price unavailable".into(),
    };
    say(&format!("{days} days: {} tokens{price}", tokens(totals)))?;
    for machine in result.field("machines").as_array().unwrap_or_default() {
        let here = if machine.field("id") == result.field("this_machine") { " (this computer)" } else { "" };
        let cost = match number(machine.field("cost")) {
            Some(cost) if is_partial(machine) => format!("${cost:.2} (priced tokens only)"),
            Some(cost) => format!("${cost:.2}"),
            None => "unpriced".into(),
        };
        say(&format!("  {}{here}: {} tokens, {cost}", machine.text("id").unwrap_or_default(), tokens(machine)))?;
    }
    let models = result.field("models").as_array().unwrap_or_default().iter().take(3);
    let models: Vec<String> = models.map(|m| format!("{} ({})", m.text("model").unwrap_or_default(), tokens(m))).collect();
    say(&format!("Top models: {}", models.join(", ")))
}

fn real_path(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let parent = absolute.parent().and_then(|parent| parent.canonicalize().ok());
    let joined = parent.zip(absolute.file_name()).map(|(parent, name)| parent.join(name));
    absolute.canonicalize().ok().or(joined).unwrap_or(absolute)
}

fn stored_quota(args: &Args) -> io::Result<i32> {
    let now = Stamp::now();
    let today = local_day(now.epoch()).ok_or_else(|| io::Error::other("The clock is out of range"))?;
    let out = args.text("--out").map(Path::new);
    if out.is_some_and(|out| real_path(out) == real_path(&data_path(SAMPLE_FILE))) {
        return Err(io::Error::other("output path is the quota history source; choose a different file"));
    }
    let mut rows: Vec<Daily> = read_daily_quota(now, args.has("--export"))?;
    if let Some(provider) = args.text("--provider") {
        rows.retain(|row| row.provider == provider);
    }
    if args.has("--summary") {
        let style = json::Style { ascii: true, compact: false, indent: true };
        console::print(format!("{}\n", json::render(&summaries(&rows, today).into(), style)).as_bytes());
        return Ok(0);
    }
    if let Some(days) = args.number("--days") {
        rows.retain(|row| row.day >= Day(today.0 - days + 1));
    }
    let format = if args.text("--export") == Some("csv") { Format::Csv } else { Format::Json };
    if let Some(text) = export_history(rows, format, out)? {
        console::print(text.as_bytes());
    }
    Ok(0)
}

pub fn run_history(args: &Args) -> Outcome {
    let is_export = args.has("--export");
    if (args.has("--days") || args.has("--out")) && !is_export {
        return Ok(mistake("--days and --out require --export")?);
    }
    if args.number("--days").is_some_and(|days| !(1..=quota_history::HISTORY_DAYS).contains(&days)) {
        return Ok(mistake(format!("--days must be between 1 and {}", quota_history::HISTORY_DAYS))?);
    }
    if !is_export && !args.has("--summary") {
        return token_history(args);
    }
    if args.has("--json") && is_export {
        return Ok(mistake("select the output format with --export")?);
    }
    stored_quota(args).or_else(|error| {
        eprintln!("Unable to read or export quota history: {}", describe_error(&error, None));
        Ok(2)
    })
}

pub fn run_notify(args: &Args) -> Outcome {
    let print = |value: Value| say(&json::dumps(&value));
    if args.has("--dry-run") {
        return say_json(notifications::dry_run(Stamp::now()));
    }
    if args.has("--webhook-status") {
        return print(obj! { "saved" => notification_delivery::has_webhook() }.into());
    }
    if args.has("--set-webhook") || args.has("--clear-webhook") {
        let is_set = args.has("--set-webhook");
        let text = if is_set { console::read(4098)? } else { Vec::new() };
        let url = str::from_utf8(&text);
        if url.is_err() || !notification_delivery::set_webhook(url.ok().filter(|_| is_set).map(strip)) {
            eprintln!("Unable to save webhook URL. Use an HTTPS URL.");
            return Ok(2);
        }
        return print(obj! { "saved" => is_set }.into());
    }
    let is_test = args.has("--test");
    let result = if is_test {
        notification_delivery::deliver_test(args.has("--desktop-only"))
    } else if args.has("--deliver") {
        let Ok(events) = json::parse_bytes(&console::read(u64::MAX)?) else { return Ok(2) };
        notification_delivery::deliver(&events.objects().cloned().collect::<Vec<_>>(), false)?
    } else {
        return Ok(mistake("one of the arguments --test --dry-run is required")?);
    };
    if args.has("--report") {
        return print(result.into());
    }
    let failures = result.field("failures").as_array().unwrap_or_default();
    for channel in failures.iter().filter_map(Value::as_str) {
        eprintln!("AI Usage {}{channel} notification failed.", if is_test { "test " } else { "" });
    }
    if is_test && failures.is_empty() {
        say("Test notification sent.")?;
    }
    Ok(i32::from(is_test && !failures.is_empty()))
}

pub fn run_detect(_: &Args) -> Outcome {
    let rows = PROVIDERS.iter().map(|meta| obj! { "id" => meta.id, "detected" => meta.detect(), "auth" => meta.auth });
    say_json(rows.collect::<Vec<_>>())
}

pub fn run_doctor(args: &Args) -> Outcome {
    say_json(collector::doctor(args.has("--live"))?)
}

fn edit_config(change: impl FnOnce(&mut config::Config)) -> Outcome {
    config::edit(change).map(|()| 0).or_else(|_| {
        eprintln!("Unable to update provider configuration.");
        Ok(2)
    })
}

fn enable(selected: &[&str]) -> Outcome {
    edit_config(|config| {
        for provider in &mut config.providers {
            provider.enabled = selected.contains(&provider.id.as_str());
        }
        config.initialized = true;
    })
}

pub fn run_init(_: &Args) -> Outcome {
    say("Choose what to track. No provider is enabled until you finish.")?;
    let mut selected = Vec::new();
    for meta in &PROVIDERS {
        let found = if meta.detect() { "detected" } else { "not detected" };
        print!("{} ({found}): {} Enable? [y/N] ", meta.id, meta.disclosure);
        io::stdout().flush()?;
        let mut answer = String::new();
        if io::stdin().read_line(&mut answer)? == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "No answer; nothing was changed").into());
        }
        if matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
            selected.push(meta.id);
        }
    }
    enable(&selected)
}

pub fn run_configure(args: &Args) -> Outcome {
    for provider in &args.words {
        check_provider("providers", provider)?;
    }
    enable(&args.words.iter().map(String::as_str).collect::<Vec<_>>())
}

fn switch(args: &Args) -> Result<bool, Stop> {
    check_choice("mode", args.word(), &SWITCH)?;
    Ok(args.word() == "on")
}

pub fn run_local_history(args: &Args) -> Outcome {
    let is_on = switch(args)?;
    let provider = args.text("--provider").unwrap_or("claude");
    edit_config(|config| {
        if let Some(settings) = config.provider_mut(provider) {
            settings.local_history = is_on;
        }
    })
}

pub fn run_reset_grants(args: &Args) -> Outcome {
    let is_on = switch(args)?;
    edit_config(|config| {
        if let Some(settings) = config.provider_mut("claude") {
            settings.reset_grants = is_on;
        }
    })
}

/// Consent state for the settings window.
pub fn provider_config() -> Result<Object, config::Unreadable> {
    let config = config::load()?;
    let detected: Object = PROVIDERS.iter().map(|meta| (meta.id.to_owned(), meta.detect().into())).collect();
    let disclosures: Object = PROVIDERS.iter().map(|meta| (meta.id.to_owned(), meta.disclosure.into())).collect();
    let result = obj! { "detected" => detected, "disclosures" => disclosures };
    Ok(config.to_object(true).iter().fold(result, |result, (key, value)| result.with(key, value)))
}

pub fn run_provider_config(_: &Args) -> Outcome {
    say(&json::dumps(&provider_config()?.into()))
}

pub fn run_key(args: &Args) -> Outcome {
    let [action, provider] = args.words.as_slice() else {
        return Ok(mistake("the following arguments are required: key_command, provider")?);
    };
    check_choice("key_command", action, &["set", "clear"])?;
    check_choice("provider", provider, &KEYED)?;
    let mut key = String::new();
    let mut result = Ok(());
    if action == "set" {
        result = io::stdin().read_to_string(&mut key).map(|_| ());
        if result.is_ok() && strip(&key).is_empty() {
            return Ok(2);
        }
    }
    let result = result.and_then(|()| update_secret(provider, (action == "set").then(|| strip(&key))));
    result.map(|()| 0).or_else(|_| {
        eprintln!("Unable to update the API key store.");
        Ok(2)
    })
}

pub fn run_daemon(args: &Args) -> Outcome {
    let interval = args.number("--interval").map_or(config::load_or_default().interval, i128::from);
    collector::daemon(interval.clamp(30, i128::from(u32::MAX)) as u64)
}

pub fn run_hook_command(args: &Args) -> Outcome {
    check_choice("provider", args.word(), &["claude", "agy"])?;
    Ok(run_hook(args.word(), chain(args)?))
}

pub fn run_pace(args: &Args) -> Outcome {
    if args.has("--purge") {
        collector::purge_pace()?;
        return Ok(0);
    }
    let snapshot = match args.text("--from-file") {
        Some(path) => match crate::paths::read_json(Path::new(path)) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                eprintln!("Unable to read snapshot: {}", describe_error(&error, Some(Path::new(path))));
                return Ok(2);
            }
        },
        None => collector::collect(&HashSet::new())?.into(),
    };
    let mode = match () {
        () if args.has("--json") => pace::Mode::Json,
        () if args.has("--line") => pace::Mode::Line,
        () => pace::Mode::Table,
    };
    let report = pace::run(&snapshot, mode, !args.has("--no-log"), !args.has("--from-file"))?;
    let report = collector::printable(report);
    match mode {
        pace::Mode::Json => say_json(report),
        pace::Mode::Line => say(&pace::render_line(&report)),
        pace::Mode::Table => say(&pace::render_table(&report)),
    }
}

pub fn queue_result(result: io::Result<()>) -> Outcome {
    result.map(|()| 0).or_else(|error| {
        eprintln!("Queue: {}", queue::describe(&error));
        Ok(1)
    })
}

pub fn run_queue_add(args: &Args) -> Outcome {
    let condition = args.text("--when").unwrap_or("reset");
    if !queue::is_condition(condition) {
        return Ok(mistake("argument --when: expected reset or percent<N with N from 1 to 100")?);
    }
    match args.words.split_first() {
        Some((first, command)) if first == "--" && queue::is_runnable(command) => {
            let provider = args.text("--provider").unwrap_or("codex");
            queue_result(queue::add(provider, condition, command).map(|id| drop(say(&id))))
        }
        _ => Ok(mistake("queue add requires -- followed by an executable and its arguments")?),
    }
}

pub fn run_queue_list(args: &Args) -> Outcome {
    queue_result(queue::list(args.has("--summary")).map(|jobs| drop(say(&json::dumps(&jobs.into())))))
}

pub fn run_queue_remove(args: &Args) -> Outcome {
    let id = args.word();
    queue_result(queue::remove(id).map(|()| drop(say(id))))
}

pub fn run_service_status(args: &Args) -> Outcome {
    if service_status::is_enabled() {
        service_status::refresh_snapshot(&args.words)?;
    }
    Ok(0)
}
