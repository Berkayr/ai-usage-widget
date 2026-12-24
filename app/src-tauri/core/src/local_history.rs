//! Token history from Claude Code and Antigravity CLI logs, reduced to counts and model names.
use crate::json::{self, Object, Value};
use crate::obj;
use crate::paths::{env, user_home};
use crate::privacy::{is_private_model_label, is_windows_path};
use crate::time::{Day, Stamp};
use crate::value::{integer, is_encodable, is_number, number, round_to, truthy};
use memchr::memmem::Finder;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const HISTORY_DAYS: i64 = 180;
const MAX_TOKENS: i128 = 1_000_000_000_000; // Larger counters are corrupt data, not usage.

/// Dollars per million tokens: input, output, cache read.
const PRICES: [(&str, [f64; 3]); 12] = [
    ("claude-fable-5-1", [10.0, 50.0, 0.25]),
    ("claude-fable-5", [10.0, 50.0, 1.0]),
    ("claude-opus-5-5", [4.0, 20.0, 0.2]),
    ("claude-opus-5", [5.0, 25.0, 0.5]),
    ("claude-opus-4-8", [5.0, 25.0, 0.5]),
    ("claude-opus-4-7", [5.0, 25.0, 0.5]),
    ("claude-opus-4-6", [5.0, 25.0, 0.5]),
    ("claude-sonnet-5-5", [2.0, 10.0, 0.2]),
    ("claude-sonnet-5", [2.0, 10.0, 0.2]),
    ("claude-sonnet-4-6", [3.0, 15.0, 0.3]),
    ("claude-haiku-5-5", [0.1, 0.5, 0.01]),
    ("claude-haiku-4-5", [1.0, 5.0, 0.1]),
];

/// Model names may end in a release date.
fn price(model: &str) -> Option<[f64; 3]> {
    let base = match model.rsplit_once('-') {
        Some((base, date)) if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) => base,
        _ => model,
    };
    PRICES.iter().find(|(name, _)| *name == base).map(|(_, prices)| *prices)
}

fn machine(cwd: &Value) -> &'static str {
    match cwd.as_str() {
        Some(path) if is_windows_path(path) => "windows",
        Some(path) if path.starts_with("/Users/") => "macos",
        Some(path) if path.starts_with('/') => "linux",
        _ => "unknown",
    }
}

const THIS_MACHINE: &str = if cfg!(target_os = "macos") { "macos" } else { "linux" };

/// The current local time and the start of the oldest supported local day.
pub fn window() -> Option<(Stamp, Stamp)> {
    let now = Stamp::now().local()?;
    Some((now, Stamp::local_midnight(Day(now.day().0 - HISTORY_DAYS + 1))?))
}

struct Message {
    stamp: Stamp,
    model: String,
    machine: &'static str,
    input: i128,
    output: i128,
    cache_read: i128,
    cache_write: i128,
    write_5m: i128,
    write_1h: i128,
    fast: bool,
}

impl Message {
    fn tokens(&self) -> i128 {
        self.input + self.output + self.cache_read + self.cache_write
    }
    fn cost(&self) -> Option<f64> {
        let [input, output, read] = price(&self.model)?;
        let other_writes = (self.cache_write - self.write_5m - self.write_1h).max(0);
        let total = (self.input as f64 * input
            + self.output as f64 * output
            + self.cache_read as f64 * read
            + self.write_5m as f64 * input * 1.25
            + self.write_1h as f64 * input * 2.0
            + other_writes as f64 * input * 1.25)
            / 1_000_000.0;
        Some(if self.fast { total * 2.0 } else { total })
    }
}

/// Tokens with the cost of the part that has a known price.
#[derive(Default)]
struct Total {
    tokens: i128,
    unpriced: i128,
    cost: Option<f64>,
}

impl Total {
    fn add(&mut self, tokens: i128, cost: Option<f64>) {
        self.tokens += tokens;
        match cost {
            Some(cost) => *self.cost.get_or_insert(0.0) += cost,
            None => self.unpriced += tokens,
        }
    }
    fn dollars(&self) -> Option<f64> {
        self.cost.map(|cost| round_to(cost, 2))
    }
}

#[derive(Default)]
struct DayTotal {
    total: Total,
    parts: [i128; 4],
    machines: BTreeMap<&'static str, i128>,
}

/// Running totals; feeding messages one at a time keeps large logs out of memory.
struct Summary {
    now: Stamp,
    priced: bool,
    daily: BTreeMap<Day, DayTotal>,
    models: HashMap<String, Total>,
    machines: BTreeMap<&'static str, Total>,
    heatmap: [[i128; 24]; 7],
    today_hourly: [i128; 24],
    total: Total,
}

fn by_tokens<K: Ord>(totals: impl IntoIterator<Item = (K, Total)>) -> Vec<(K, Total)> {
    let mut rows: Vec<_> = totals.into_iter().collect();
    rows.sort_by(|(a_name, a), (b_name, b)| b.tokens.cmp(&a.tokens).then_with(|| a_name.cmp(b_name)));
    rows
}

impl Summary {
    fn new(now: Stamp, priced: bool) -> Self {
        Self {
            now,
            priced,
            daily: BTreeMap::new(),
            models: HashMap::new(),
            machines: BTreeMap::new(),
            heatmap: [[0; 24]; 7],
            today_hourly: [0; 24],
            total: Total::default(),
        }
    }

    fn add(&mut self, message: Message) {
        let tokens = message.tokens();
        let cost = if self.priced { message.cost() } else { None };
        let (day, hour) = (message.stamp.day(), message.stamp.hour());
        if day == self.now.day() {
            self.today_hourly[hour] += tokens;
        }
        self.heatmap[day.weekday() as usize][hour] += tokens;
        let daily = self.daily.entry(day).or_default();
        daily.total.add(tokens, cost);
        let parts = [message.input, message.output, message.cache_read, message.cache_write];
        daily.parts.iter_mut().zip(parts).for_each(|(sum, part)| *sum += part);
        *daily.machines.entry(message.machine).or_default() += tokens;
        self.machines.entry(message.machine).or_default().add(tokens, cost);
        self.total.add(tokens, cost);
        let model = if is_private_model_label(&message.model) { "unknown".to_owned() } else { message.model };
        self.models.entry(model).or_default().add(tokens, cost);
    }

    fn finish(self, source: &str) -> Object {
        let machines = by_tokens(self.machines).into_iter().map(|(name, total)| {
            obj! { "id" => name, "tokens" => total.tokens, "cost" => total.dollars(), "unpriced_tokens" => total.unpriced }
        });
        let daily = self.daily.into_iter().map(|(day, row)| {
            let [input, output, read, write] = row.parts;
            let machines: Object = row.machines.into_iter().map(|(name, tokens)| (name.to_owned(), tokens.into())).collect();
            obj! {
                "date" => day.iso(), "tokens" => row.total.tokens, "input" => input, "output" => output,
                "cache_read" => read, "cache_write" => write, "cost" => row.total.dollars(),
                "by_machine" => machines, "unpriced_tokens" => row.total.unpriced,
            }
        });
        let models = by_tokens(self.models)
            .into_iter()
            .map(|(name, total)| obj! { "model" => name, "tokens" => total.tokens, "cost" => total.dollars() });
        obj! {
            "scope" => "local", "source" => source, "unit" => "tokens", "missing_days_unknown" => true,
            "this_machine" => THIS_MACHINE, "machines" => machines.collect::<Vec<_>>(),
            "computed_at" => self.now.iso(), "prices_as_of" => self.priced.then_some("2026-10-06"), "currency" => "USD",
            "daily" => daily.collect::<Vec<_>>(), "models" => models.collect::<Vec<_>>(),
            "heatmap" => self.heatmap.map(|row| row.to_vec()).to_vec(), "today_hourly" => self.today_hourly.to_vec(),
            "totals" => obj! {
                "tokens" => self.total.tokens, "cost" => self.total.dollars(), "unpriced_tokens" => self.total.unpriced,
            },
        }
    }
}

/// Open a regular file; a path that became a pipe must not block.
pub fn open_regular(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new().read(true).custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32).open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("Not a regular file"));
    }
    Ok(file)
}

pub fn modified(info: &fs::Metadata) -> f64 {
    info.mtime() as f64 + 1e-9 * info.mtime_nsec() as f64
}

/// Files below a folder in a stable order, without following linked folders.
pub fn files_below(root: &Path, include_hidden: bool, wanted: &dyn Fn(&str) -> bool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                if include_hidden || !name.starts_with('.') {
                    folders.push(entry.path());
                }
            } else if wanted(&name) {
                found.push(entry.path());
            }
        }
    }
    found.sort();
    found
}

/// Call `each` with every line that contains `needle`.
pub fn matching_lines(path: &Path, needle: &str, mut each: impl FnMut(&[u8])) -> io::Result<()> {
    let finder = Finder::new(needle);
    let mut reader = BufReader::with_capacity(256 * 1024, open_regular(path)?);
    let mut line = Vec::new();
    while reader.read_until(b'\n', &mut line)? > 0 {
        if finder.find(&line).is_some() {
            each(&line);
        }
        line.clear();
    }
    Ok(())
}

/// Token counts may be integers, integral floats or integer text.
fn token_count(usage: &Object, field: &str) -> Option<i128> {
    let value = usage.get(field).unwrap_or(&Value::Int(0));
    let count = integer(value)?;
    let exact = !matches!(value, Value::Bool(_)) && (!is_number(value) || number(value) == Some(count as f64));
    (exact && (0..=MAX_TOKENS).contains(&count)).then_some(count)
}

/// Identifiers are normally text; other scalars still tell messages apart.
fn identifier(value: &Value) -> Option<String> {
    (truthy(value) && value.as_array().is_none() && value.as_object().is_none()).then(|| json::line(value))
}

/// Streaming repeats a message under one key; only the final row has the full output count.
type MessageKey = (&'static str, String, String);

#[derive(Default)]
struct Messages {
    index: HashMap<MessageKey, usize>,
    rows: Vec<Message>,
}

impl Messages {
    fn read_line(&mut self, line: &[u8], now: Stamp, cutoff: Stamp) -> Option<()> {
        let entry = json::parse_bytes(line).ok()?;
        let message = entry.field("message");
        let usage = message.field("usage").as_object()?;
        if entry.text("type") != Some("assistant") {
            return None;
        }
        let model = message.text("model").filter(|model| *model != "<synthetic>" && is_encodable(model))?;
        let machine = machine(entry.field("cwd"));
        let key = (machine, identifier(message.field("id"))?, identifier(entry.field("requestId"))?);
        let stamp = Stamp::parse(entry.text("timestamp")?)?.local()?;
        if stamp < cutoff || stamp > now {
            return None;
        }
        let output = token_count(usage, "output_tokens")?;
        let known = self.index.get(&key).copied();
        if known.is_some_and(|index| self.rows[index].output >= output) {
            return None;
        }
        let mut cache_write = token_count(usage, "cache_creation_input_tokens")?;
        let (mut write_5m, mut write_1h) = (cache_write, 0);
        if let Value::Object(detail) = usage.field("cache_creation") {
            write_5m = token_count(detail, "ephemeral_5m_input_tokens")?;
            write_1h = token_count(detail, "ephemeral_1h_input_tokens")?;
            if !usage.contains("cache_creation_input_tokens") {
                cache_write = write_5m + write_1h;
            }
            if write_5m + write_1h > cache_write || cache_write > MAX_TOKENS {
                return None;
            }
        }
        let row = Message {
            stamp,
            model: model.to_owned(),
            machine,
            input: token_count(usage, "input_tokens")?,
            output,
            cache_read: token_count(usage, "cache_read_input_tokens")?,
            cache_write,
            write_5m,
            write_1h,
            fast: usage.text("speed") == Some("fast"),
        };
        match known {
            Some(index) => self.rows[index] = row,
            None => {
                self.index.insert(key, self.rows.len());
                self.rows.push(row);
            }
        }
        Some(())
    }
}

pub fn claude_history() -> Option<Object> {
    let (now, cutoff) = window()?;
    let root = env("CLAUDE_CONFIG_DIR").map_or_else(|| user_home().join(".claude"), PathBuf::from).join("projects");
    let mut messages = Messages::default();
    for path in files_below(&root, false, &|name| name.ends_with(".jsonl")) {
        let current = path.metadata().is_ok_and(|info| info.is_file() && modified(&info) >= cutoff.epoch());
        if current {
            // A file that fails midway keeps the messages read so far.
            let _ = matching_lines(&path, "\"usage\"", |line| {
                let _ = messages.read_line(line, now, cutoff);
            });
        }
    }
    if messages.rows.is_empty() {
        return None;
    }
    let mut summary = Summary::new(now, true);
    messages.rows.into_iter().for_each(|message| summary.add(message));
    Some(summary.finish("claude-code-logs"))
}

// Antigravity CLI conversation databases. The format is unofficial and may change without notice.
const MAX_BLOB: usize = 1 << 24; // Larger protobuf blobs are treated as malformed.
const MAX_FIELDS: usize = 100_000; // Fields per message, and step ids per generation.
const MAX_GEMINI_MODELS: usize = 1024; // Additional names are counted under "unknown".

struct Malformed;

enum Wire<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Fixed,
}

fn varint(buffer: &mut &[u8]) -> Result<u64, Malformed> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = buffer.split_first().ok_or(Malformed)?;
        *buffer = rest;
        if shift == 63 && byte > 1 {
            return Err(Malformed);
        }
        value |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(Malformed)
}

/// One protobuf message as (field number, value) pairs.
fn fields(mut buffer: &[u8]) -> Result<Vec<(u64, Wire<'_>)>, Malformed> {
    let mut result = Vec::new();
    if buffer.len() > MAX_BLOB {
        return Err(Malformed);
    }
    while !buffer.is_empty() {
        let key = varint(&mut buffer)?;
        let (field, wire) = (key >> 3, key & 7);
        if result.len() >= MAX_FIELDS || !(1..1 << 29).contains(&field) {
            return Err(Malformed);
        }
        let size = match wire {
            0 => {
                result.push((field, Wire::Number(varint(&mut buffer)?)));
                continue;
            }
            1 => 8,
            2 => varint(&mut buffer)? as usize,
            5 => 4,
            _ => return Err(Malformed),
        };
        let (value, rest) = buffer.split_at_checked(size).ok_or(Malformed)?;
        buffer = rest;
        result.push((field, if wire == 2 { Wire::Bytes(value) } else { Wire::Fixed }));
    }
    Ok(result)
}

fn last_bytes<'a>(message: &[(u64, Wire<'a>)], number: u64) -> Option<&'a [u8]> {
    message.iter().rev().find_map(|(field, value)| match value {
        Wire::Bytes(bytes) if *field == number => Some(*bytes),
        _ => None,
    })
}

fn model_name<'a>(meta: &[(u64, Wire<'a>)]) -> &'a str {
    let readable = |text: &&str| (1..=80).contains(&text.len()) && text.bytes().all(|b| (b' '..=b'~').contains(&b));
    [21, 19]
        .into_iter()
        .filter_map(|number| last_bytes(meta, number))
        .filter_map(|bytes| std::str::from_utf8(bytes).ok())
        .find(readable)
        .unwrap_or("unknown")
}

struct Generation {
    steps: Vec<u64>,
    model: String,
    /// Protobuf fields 2 to 5: input, output, cache write, cache read.
    counts: [i128; 4],
}

fn generation(blob: &[u8]) -> Result<Generation, Malformed> {
    let (mut steps, mut meta) = (Vec::new(), Vec::new());
    for (field, value) in fields(blob)? {
        match (field, value) {
            (2, Wire::Bytes(mut packed)) => {
                while !packed.is_empty() && steps.len() <= MAX_FIELDS {
                    steps.push(varint(&mut packed)?);
                }
            }
            (2, Wire::Number(step)) => steps.push(step),
            (1, Wire::Bytes(bytes)) => meta = fields(bytes)?,
            _ => {}
        }
        if steps.len() > MAX_FIELDS {
            return Err(Malformed);
        }
    }
    let mut counts = [0; 4];
    // Field 3 already includes thinking tokens; fields 9 and 10 are deliberately ignored.
    for (field, value) in fields(last_bytes(&meta, 4).unwrap_or_default())? {
        if let (2..=5, Wire::Number(count)) = (field, value) {
            counts[field as usize - 2] = i128::from(count);
        }
    }
    if counts.iter().any(|count| *count > MAX_TOKENS) {
        return Err(Malformed);
    }
    Ok(Generation { steps, model: model_name(&meta).to_owned(), counts })
}

fn step_seconds(blob: &[u8]) -> Result<Option<u64>, Malformed> {
    for (field, value) in fields(blob)? {
        if let (1, Wire::Bytes(bytes)) = (field, value) {
            for (inner, seconds) in fields(bytes)? {
                if let (1, Wire::Number(seconds)) = (inner, seconds) {
                    return Ok(Some(seconds));
                }
            }
        }
    }
    Ok(None)
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn open_conversation(path: &Path) -> rusqlite::Result<Connection> {
    let wal = beside(path, "-wal").metadata().is_ok_and(|info| info.len() > 0);
    // Plain read-only access leaves empty -wal and -shm files behind; only a live writer needs the WAL.
    let mode = if wal && beside(path, "-shm").exists() { "mode=ro" } else { "immutable=1" };
    let path = path.to_string_lossy().replace('%', "%25").replace('?', "%3f").replace('#', "%23");
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = Connection::open_with_flags(format!("file:{path}?{mode}"), flags)?;
    connection.busy_timeout(Duration::from_secs(1))?;
    connection.execute_batch("PRAGMA query_only = ON; BEGIN")?;
    Ok(connection)
}

/// Stream usage from one read-only snapshot of the conversation.
fn read_conversation(path: &Path, now: Stamp, mut each: impl FnMut(Stamp, Generation)) -> rusqlite::Result<()> {
    let connection = open_conversation(path)?;
    let mut step_query = connection.prepare(
        "SELECT CASE WHEN typeof(metadata) = 'blob' AND length(metadata) <= ? THEN metadata END FROM steps WHERE idx = ?",
    )?;
    let mut known: HashMap<u64, Option<Stamp>> = HashMap::new();
    let mut step_stamp = |step: u64| -> rusqlite::Result<Option<Stamp>> {
        // Protobuf ids can exceed SQLite's signed integer range.
        let Ok(index) = i64::try_from(step) else { return Ok(None) };
        if let Some(stamp) = known.get(&step) {
            return Ok(*stamp);
        }
        let blob: Option<Option<Vec<u8>>> = step_query.query_row((MAX_BLOB as i64, index), |row| row.get(0)).optional()?;
        let seconds = blob.flatten().and_then(|blob| step_seconds(&blob).ok().flatten());
        let stamp = seconds.and_then(|seconds| Stamp::from_epoch(seconds as f64)?.local());
        known.insert(step, stamp);
        Ok(stamp)
    };
    let mut query = connection
        .prepare("SELECT CASE WHEN typeof(data) = 'blob' AND length(data) <= ? THEN data END FROM gen_metadata ORDER BY idx")?;
    let mut rows = query.query([MAX_BLOB as i64])?;
    let mut previous = None;
    while let Some(row) = rows.next()? {
        let Some(blob) = row.get::<_, Option<Vec<u8>>>(0)? else { continue };
        let Ok(generation) = generation(&blob) else { continue };
        // A future step does not hide a later usable timestamp.
        let (mut stamp, mut has_future_step) = (None, false);
        for step in &generation.steps {
            match step_stamp(*step)? {
                Some(found) if found <= now => {
                    stamp = Some(found);
                    break;
                }
                found => has_future_step |= found.is_some(),
            }
        }
        if stamp.is_none() && has_future_step {
            continue;
        }
        previous = stamp.or(previous);
        if let Some(stamp) = previous {
            each(stamp, generation);
        }
    }
    Ok(())
}

pub fn gemini_history() -> Option<Object> {
    let (now, cutoff) = window()?;
    let root = user_home().join(".gemini/antigravity-cli/conversations");
    let mut paths: Vec<PathBuf> = fs::read_dir(root).ok()?.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    let mut summary = Summary::new(now, false);
    let mut models = HashSet::from(["unknown".to_owned()]);
    for path in paths.iter().filter(|path| path.to_string_lossy().ends_with(".db")) {
        let newest = [path.clone(), beside(path, "-wal")]
            .iter()
            .filter_map(|file| file.metadata().ok())
            .fold(0.0, |newest, info| modified(&info).max(newest));
        if newest < cutoff.epoch() {
            continue;
        }
        // A damaged database keeps the rows read before the error.
        let _ = read_conversation(path, now, |stamp, generation| {
            let [input, output, cache_write, cache_read] = generation.counts;
            if stamp < cutoff || generation.counts.iter().sum::<i128>() == 0 {
                return;
            }
            let known = models.contains(&generation.model)
                || (models.len() < MAX_GEMINI_MODELS && models.insert(generation.model.clone()));
            let model = if known { generation.model } else { "unknown".to_owned() };
            summary.add(Message {
                stamp,
                model,
                machine: THIS_MACHINE,
                input,
                output,
                cache_read,
                cache_write,
                write_5m: 0,
                write_1h: 0,
                fast: false,
            });
        });
    }
    (!summary.daily.is_empty()).then(|| summary.finish("antigravity-cli-logs"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_dated_models() {
        assert_eq!(price("claude-opus-5-5-20261001"), Some([4.0, 20.0, 0.2]));
        assert_eq!(price("claude-opus-5-5-2026"), None);
    }

    #[test]
    fn rejects_malformed_protobuf() {
        for bytes in [&[0x08][..], &[0x00, 0x01], &[0x12, 0x05, 0x01], &[0x0b], &[0xff; 11]] {
            assert!(fields(bytes).is_err(), "{bytes:?}");
        }
        assert_eq!(fields(&[0x08, 0x96, 0x01]).ok().map(|f| f.len()), Some(1));
    }
}
