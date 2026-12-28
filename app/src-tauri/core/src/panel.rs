//! Quota panel for a terminal, drawn from the shared snapshot only.
use crate::bar::{RESET_DUE, amount, pool_key, remaining};
use crate::display_privacy::private_snapshot;
use crate::json::{LONE_SURROGATE, Object, Value};
use crate::limit_meters::project_limit_meters;
use crate::obj;
use crate::paths::{desktop_settings, setting_enabled};
use crate::samples::date;
use crate::statusline::{
    active_providers, cells, duration, limit_hidden, limit_minutes, percent_color, provider_hidden, read_snapshot,
    stored_forecast, window_usage,
};
use crate::time::Stamp;
use crate::value::{first_truthy, single_line, truthy};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::termios::{LocalModes, OptionalActions, SpecialCodeIndex, Termios, isatty, tcgetattr, tcgetwinsize, tcsetattr};
use signal_hook::consts::{SIGINT, SIGTERM};
use signal_hook::low_level::pipe;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;

const BAR: usize = 20;
const EMPTY: &str = "No quota data yet. Open AI Usage or run: quotacore write";
const ALL_HIDDEN: &str = "Every provider is hidden. Show one in AI Usage: Settings, Providers";
const ALL_DISABLED: &str = "No provider is enabled. Enable one in AI Usage: Settings, Providers";

#[derive(Clone, Copy, Default)]
pub struct Options {
    pub no_color: bool,
    pub ascii: bool,
    pub width: Option<usize>,
}

/// How to draw: a width of 0 is unlimited.
#[derive(Clone, Copy)]
struct Style {
    width: usize,
    color: bool,
    ascii: bool,
}

fn state_note(state: Option<&str>) -> Option<&'static str> {
    Some(match state? {
        "AUTH_REQUIRED" => "Sign-in needed",
        "RATE_LIMITED" => "Rate limited",
        "NO_SUBSCRIPTION" => "No subscription",
        "NOT_INSTALLED" => "Not installed",
        "SCHEMA_CHANGED" => "Provider response changed",
        _ => return None,
    })
}

fn clip(text: &str, width: usize) -> String {
    if width == 0 || cells(text) <= width {
        return text.to_owned();
    }
    let mut text = text.to_owned();
    while !text.is_empty() && cells(&text) > width - 1 {
        text.pop();
    }
    text + "…"
}

/// Greedy word wrap that splits words longer than a line.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let mut word: Vec<char> = word.chars().collect();
        let used = line.chars().count();
        if used > 0 && used + 1 + word.len() <= width {
            line.push(' ');
        } else if word.len() > width && used > 0 && used + 1 < width {
            line.push(' ');
            line.extend(word.drain(..width - used - 1));
            lines.push(std::mem::take(&mut line));
        } else if used > 0 {
            lines.push(std::mem::take(&mut line));
        }
        while word.len() > width {
            lines.push(word.drain(..width).collect());
        }
        line.extend(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn bar(used: f64, cells: usize, ascii: bool) -> String {
    let (full, empty) = if ascii { ("#", "-") } else { ("█", "░") };
    // A started quota never looks untouched and an unfinished one never looks full.
    let filled = ((used * cells as f64 / 100.0).round_ties_even() as usize).max(usize::from(used > 0.0));
    let filled = filled.min(cells - usize::from(used < 100.0));
    full.repeat(filled) + &empty.repeat(cells - filled)
}

fn reset_text(value: &Value, now: Stamp, local: bool) -> String {
    let left = remaining(value, now);
    if left == "?" {
        return String::new();
    }
    if left == RESET_DUE {
        return "awaiting refresh".into();
    }
    let clock = || {
        let (reset, today) = (date(value)?.local()?, now.local()?.day());
        let day = if reset.day() == today { String::new() } else { format!("{} ", reset.day().iso()) };
        let minutes = reset.minute_of_day();
        Some(format!("resets {day}{:02}:{:02} {}", minutes / 60, minutes % 60, reset.offset_text()))
    };
    let clock = if local { clock() } else { None };
    clock.unwrap_or_else(|| format!("resets {left}"))
}

fn age(provider: &Object, snapshot: &Object, now: Stamp) -> String {
    let stamp = first_truthy([provider.field("captured_at")]).unwrap_or(snapshot.field("generated_at"));
    let captured = stamp.as_str().filter(|text| Stamp::has_offset(text)).and_then(Stamp::parse);
    match captured.map_or(0, |captured| now.since(captured) as i64 / 60) {
        ..1 => "cached".into(),
        minutes @ 1..60 => format!("cached {minutes}m ago"),
        minutes @ 60..1440 => format!("cached {}h ago", minutes / 60),
        minutes => format!("cached {}d ago", minutes / 1440),
    }
}

/// One limit; balances have no percentage.
struct Row {
    label: String,
    used: Option<f64>,
    percent: String,
    details: Vec<String>,
}

fn provider_rows(provider: &Object, now: Stamp, local_reset: bool) -> Vec<Row> {
    let mut rows = Vec::new();
    for window in provider.field("windows").objects() {
        let usage = window_usage(provider, window, now);
        if usage.used.is_none() {
            continue;
        }
        let limit = limit_minutes(stored_forecast(provider, window, now), now);
        // A partial reading keeps the last value of the limits it left out.
        let is_carried = truthy(window.field("stale")) && !truthy(provider.field("stale"));
        let details = [
            reset_text(window.field("resets_at"), now, local_reset),
            limit.map(|minutes| format!("limit in {}", duration(minutes))).unwrap_or_default(),
            if is_carried { age(window, &Object::new(), now) } else { String::new() },
        ];
        let label = match (single_line(window.field("label")), window.text("kind")) {
            (label, _) if !label.is_empty() => label,
            (_, Some("session")) => "5 hour".into(),
            (_, Some("weekly")) => "7 day".into(),
            _ => "Quota".into(),
        };
        let details = details.into_iter().filter(|part| !part.is_empty()).collect();
        rows.push(Row { label, used: usage.used, percent: usage.text(), details });
    }
    if matches!(provider.text("state"), Some("OK" | "STALE")) {
        for row in project_limit_meters(&provider.clone().with("limit_meters", Vec::<Value>::new())) {
            // A window already drew its row, and the projection folds its credits into it.
            if row.contains("source_window_id") {
                continue;
            }
            let label = Some(single_line(row.field("label"))).filter(|label| !label.is_empty());
            let details = vec![amount(&row, row.text("unit").unwrap_or_default()).trim().to_owned()];
            rows.push(Row { label: label.unwrap_or_else(|| "Balance".into()), used: None, percent: String::new(), details });
        }
    }
    rows
}

struct Section {
    title: String,
    rows: Vec<Row>,
}

fn section(provider: &Object, snapshot: &Object, now: Stamp, local_reset: bool, separator: &str) -> Section {
    let state = provider.text("state");
    let rows = provider_rows(provider, now, local_reset);
    let stale = truthy(provider.field("stale")) || state == Some("STALE");
    let mut note = state_note(state).map(str::to_owned).unwrap_or_default();
    if note.is_empty() && stale && !rows.is_empty() {
        note = age(provider, snapshot, now);
    }
    if rows.is_empty() && note.is_empty() {
        let measured = matches!(state, Some("OK" | "STALE"));
        note = if measured { "No visible limits" } else { "Usage unavailable" }.into();
    }
    let label = single_line(provider.field("label"));
    let name = if label.is_empty() { single_line(provider.field("id")) } else { label };
    let parts = [name, single_line(provider.field("plan")), note];
    Section { title: parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(separator), rows }
}

/// Lines for one row; details move below the bar when they do not fit beside it.
fn row_lines(row: &Row, labels: usize, bar_cells: usize, separator: &str, style: Style) -> Vec<String> {
    let Style { width, color, ascii } = style;
    let fits = |text: &str| width == 0 || cells(text) <= width;
    let label = clip(&row.label, labels);
    let start = format!("  {label}{}", " ".repeat(labels.saturating_sub(cells(&label))));
    let joined = row.details.join(separator);
    let Some(used) = row.used else {
        let balance = format!("{start} {joined}");
        return if fits(&balance) { vec![balance] } else { vec![clip(&row.label, width), clip(&joined, width)] };
    };
    let wrapped = |parts: &[String]| parts.iter().flat_map(|part| wrap(part, width)).collect::<Vec<_>>();
    if width > 0 && cells(&start) + 6 > width {
        let percent = percent_color(&clip(&row.percent, width), row.used, color);
        return [vec![clip(&row.label, width), percent], wrapped(&row.details)].concat();
    }
    let meter = if bar_cells >= 5 { format!(" {}", bar(used, bar_cells, ascii)) } else { String::new() };
    let meter = format!("{meter} {:>5}", row.percent);
    let line = format!("{start}{}", percent_color(&meter, row.used, color));
    if joined.is_empty() {
        return vec![line];
    }
    if width == 0 || cells(&start) + cells(&meter) + 2 + cells(&joined) <= width {
        return vec![format!("{line}  {joined}")];
    }
    let indent = format!("  {} ", " ".repeat(labels));
    if fits(&format!("{indent}{joined}")) {
        return vec![line, indent + &joined];
    }
    let mut lines = vec![line];
    for part in &row.details {
        let indented = format!("{indent}{part}");
        if fits(&indented) {
            lines.push(indented);
        } else {
            lines.extend(wrap(part, width));
        }
    }
    lines
}

/// Providers with the rows the user chose to see.
fn chosen_providers(snapshot: &Object, settings: &Object) -> Object {
    let visibility = settings.field("limitVisibility");
    let show_extra = settings.field("showExtraWindows").is_true();
    let shown = active_providers(snapshot).filter(|(id, _)| !provider_hidden(settings, id));
    let chosen = shown.map(|(id, provider)| {
        let rows = |key: &str| -> Vec<Object> {
            let visible = |row: &&Object| {
                let is_chosen = visibility.field(&pool_key(id, row)).is_true();
                !limit_hidden(settings, id, row) && (is_chosen || show_extra || !truthy(row.field("hidden_by_default")))
            };
            provider.field(key).objects().filter(visible).cloned().collect()
        };
        provider.clone().with("windows", rows("windows")).with("meters", rows("meters"))
    });
    // Choices are stored under real names, so rows are filtered before names are hidden.
    let chosen = obj! { "providers" => chosen.collect::<Vec<_>>() };
    if setting_enabled(settings, "privacy", "hide_account") { private_snapshot(&chosen, false) } else { chosen }
}

fn render_panel(style: Style) -> String {
    let now = Stamp::now();
    let settings = desktop_settings();
    let snapshot = read_snapshot(now);
    let separator = if style.ascii { " | " } else { " · " };
    let local_reset = settings.field("localResetTime").is_true();
    let chosen = chosen_providers(&snapshot, &settings);
    let installed = chosen.field("providers").objects().filter(|p| p.text("state") != Some("NOT_INSTALLED"));
    let sections: Vec<Section> = installed.map(|p| section(p, &snapshot, now, local_reset, separator)).collect();
    let ascii = |text: String| if style.ascii { text.replace('·', "|").replace('…', "~") } else { text };
    if sections.is_empty() {
        let is_active = active_providers(&snapshot).next().is_some();
        let message = if is_active && chosen.field("providers").objects().next().is_none() {
            ALL_HIDDEN
        } else if !is_active && snapshot.field("providers").objects().next().is_some() {
            ALL_DISABLED
        } else {
            EMPTY
        };
        return ascii(clip(message, style.width));
    }
    let widest = sections.iter().flat_map(|section| &section.rows).map(|row| cells(&row.label)).max().unwrap_or(0);
    let labels = if style.width > 0 { widest.min((style.width / 3).max(6)) } else { widest };
    // "100%" plus the estimate mark needs five cells; the bar gives way before the numbers do.
    let bar_cells = if style.width > 0 { BAR.min(style.width.saturating_sub(labels + 9)) } else { BAR };
    let mut lines = Vec::new();
    for section in &sections {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        let title = clip(&section.title, style.width);
        lines.push(if style.color { format!("\x1b[1m{title}\x1b[0m") } else { title });
        lines.extend(section.rows.iter().flat_map(|row| row_lines(row, labels, bar_cells, separator, style)));
    }
    ascii(lines.join("\n")).replace(LONE_SURROGATE, "?")
}

/// Columns and lines of the terminal. The environment wins, as in shells, except in a live panel:
/// there it may date from before a resize.
fn terminal_size(is_live: bool) -> (usize, usize) {
    let set = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<usize>().ok()).filter(|size| *size > 0);
    let window = tcgetwinsize(io::stdout()).ok();
    let pick = |name: &str, size: Option<u16>, fallback| {
        let real = size.filter(|size| *size > 0).map(usize::from);
        if is_live { real.or_else(|| set(name)) } else { set(name).or(real) }.unwrap_or(fallback)
    };
    (pick("COLUMNS", window.map(|w| w.ws_col), 80), pick("LINES", window.map(|w| w.ws_row), 24))
}

fn style(options: Options, width: Option<usize>) -> Style {
    let is_terminal = isatty(io::stdout());
    Style {
        width: width.unwrap_or_else(|| if is_terminal { terminal_size(false).0 } else { 0 }),
        color: is_terminal && !options.no_color && std::env::var_os("NO_COLOR").is_none(),
        ascii: options.ascii,
    }
}

pub fn print_panel(options: Options) -> i32 {
    let _ = writeln!(io::stdout(), "{}", render_panel(style(options, options.width)));
    0
}

enum Input {
    Keys(Vec<u8>),
    /// Close with this exit code.
    Close(i32),
}

/// A stream that becomes readable when the signal arrives.
fn signal_stream(signal: i32) -> io::Result<UnixStream> {
    let (receiver, sender) = UnixStream::pair()?;
    pipe::register(signal, sender)?;
    Ok(receiver)
}

/// The terminal's keyboard in single-key mode, restored when dropped.
struct Keyboard {
    terminal: File,
    saved: Termios,
    interrupted: UnixStream,
    terminated: UnixStream,
}

impl Keyboard {
    fn open() -> io::Result<Self> {
        let terminal = File::open("/dev/tty")?;
        let saved = tcgetattr(&terminal)?;
        // A signal would otherwise end the process before the terminal is restored.
        let (interrupted, terminated) = (signal_stream(SIGINT)?, signal_stream(SIGTERM)?);
        let mut mode = saved.clone();
        // Ctrl+C arrives as a key, so closing always restores the screen.
        mode.local_modes.remove(LocalModes::ECHO | LocalModes::ICANON | LocalModes::ISIG);
        mode.special_codes[SpecialCodeIndex::VMIN] = 1;
        mode.special_codes[SpecialCodeIndex::VTIME] = 0;
        tcsetattr(&terminal, OptionalActions::Flush, &mode)?;
        Ok(Self { terminal, saved, interrupted, terminated })
    }

    /// The pressed keys; none when it is time to redraw.
    fn wait(&self, seconds: i64) -> Input {
        let timeout = Timespec { tv_sec: seconds, tv_nsec: 0 };
        let mut events = [
            PollFd::new(&self.terminal, PollFlags::IN),
            PollFd::new(&self.interrupted, PollFlags::IN),
            PollFd::new(&self.terminated, PollFlags::IN),
        ];
        // A signal interrupts the first call; the second one finds its stream readable.
        while poll(&mut events, Some(&timeout)) == Err(Errno::INTR) {}
        let [has_keys, is_interrupted, is_terminated] = events.map(|event| !event.revents().is_empty());
        if is_terminated {
            return Input::Close(128 + SIGTERM);
        }
        if is_interrupted {
            return Input::Close(0);
        }
        let mut keys = [0; 32];
        match has_keys.then(|| (&self.terminal).read(&mut keys)) {
            None => Input::Keys(Vec::new()),
            // A longer escape sequence is a function key; escape alone closes.
            Some(Ok(size)) if size > 1 && keys[0] == 0x1b => Input::Keys(Vec::new()),
            Some(Ok(size)) if size > 0 => Input::Keys(keys[..size].to_ascii_lowercase()),
            Some(_) => Input::Close(0),
        }
    }
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        let _ = tcsetattr(&self.terminal, OptionalActions::Drain, &self.saved);
    }
}

/// The lines of one page and its spacer row.
fn page_lines<'a>(lines: &[&'a str], start: usize, rows: usize) -> Vec<&'a str> {
    let mut page: Vec<&str> = lines[start..].iter().take(rows).copied().chain([""]).collect();
    if start > 0 && !lines[start].is_empty() && !lines[start - 1].is_empty() {
        // The page starts inside a provider, so its title takes the spacer row.
        let title = lines[..start].iter().rposition(|line| line.is_empty()).map_or(0, |blank| blank + 1);
        page.pop();
        page.insert(0, lines[title]);
    }
    page
}

fn draw(page: usize, options: Options) -> io::Result<(usize, usize)> {
    let (columns, rows) = terminal_size(true);
    let text = render_panel(style(options, Some(options.width.map_or(columns, |width| width.min(columns)))));
    let lines: Vec<&str> = text.split('\n').collect();
    let rows = rows.saturating_sub(2).max(1);
    let last = (lines.len() - 1) / rows;
    let page = page.min(last);
    let mut hint = "q closes".to_owned();
    if last > 0 {
        hint = format!("{}/{}  j/k pages  {hint}", page + 1, last + 1);
    }
    let hint = clip(&hint, columns);
    let mut frame = page_lines(&lines, page * rows, rows);
    frame.push(&hint);
    let mut stdout = io::stdout().lock();
    write!(stdout, "\x1b[H{}\x1b[K\x1b[J", frame.join("\x1b[K\r\n"))?;
    stdout.flush()?;
    Ok((page, last))
}

/// Returns the exit code.
fn watch(interval: i64, options: Options, keyboard: &Keyboard) -> io::Result<i32> {
    let mut page = 0;
    loop {
        let last;
        (page, last) = draw(page, options)?;
        let keys = match keyboard.wait(interval) {
            Input::Keys(keys) => keys,
            Input::Close(code) => return Ok(code),
        };
        // Fast typing can deliver several keys in one read.
        for key in keys {
            match key {
                b'q' | 0x1b | 0x03 | 0x04 => return Ok(0),
                b'j' => page = last.min(page + 1),
                b'k' => page = page.saturating_sub(1),
                _ => {}
            }
        }
    }
}

pub fn watch_panel(interval: i64, options: Options) -> i32 {
    let keyboard = isatty(io::stdout()).then(|| Keyboard::open().ok()).flatten();
    let Some(keyboard) = keyboard else {
        eprintln!("status --watch needs a terminal; use status --panel for one reading.");
        return 2;
    };
    // The alternate screen keeps the user's scrollback intact.
    print!("\x1b[?1049h\x1b[?25l");
    let result = watch(interval, options, &keyboard);
    print!("\x1b[?25h\x1b[?1049l");
    let _ = io::stdout().flush();
    result.unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_like_the_reference() {
        assert_eq!(wrap("limit in ~2h05m", 8), ["limit in", "~2h05m"]);
        assert_eq!(wrap("resets 2026-01-02 10:00 +0000", 6), ["resets", "2026-0", "1-02", "10:00", "+0000"]);
        assert_eq!(wrap("a bcdefgh", 4), ["a bc", "defg", "h"]);
    }

    #[test]
    fn names_the_provider_a_later_page_continues() {
        let lines = ["Claude", "a", "b", "", "Codex", "c", "d"];
        assert_eq!(page_lines(&lines, 0, 2), ["Claude", "a", ""]);
        assert_eq!(page_lines(&lines, 2, 2), ["Claude", "b", ""]);
        assert_eq!(page_lines(&lines, 4, 2), ["Codex", "c", ""]);
        assert_eq!(page_lines(&lines, 6, 2), ["Codex", "d"]);
    }

    #[test]
    fn keeps_started_and_unfinished_bars_visible() {
        assert_eq!(bar(0.1, 5, true), "#----");
        assert_eq!(bar(99.9, 5, true), "####-");
        assert_eq!(bar(100.0, 5, true), "#####");
        assert_eq!(bar(0.0, 5, true), "-----");
    }
}
