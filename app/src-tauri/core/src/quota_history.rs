//! Daily quota peaks from local observations, with no account or log fields.
use crate::json::{self, Object, Value};
use crate::obj;
use crate::paths::{atomic_write, data_path, desktop_settings, hex, lock, random_bytes, setting_enabled};
use crate::schema::{canonical_window_id, identity_digest};
use crate::time::{Day, Stamp};
use crate::value::{is_number, mean, number, plain_number};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::Path;

pub const HISTORY_DAYS: i64 = 180;
const CAPTURE_TAIL_SIZE: usize = 16;

/// One stored quota observation.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub time: f64,
    pub provider: String,
    pub window: String,
    pub used: f64,
    pub reset: Option<String>,
    pub pool: Option<String>,
    pub limit: Option<String>,
    pub account: Option<String>,
    pub captured: bool,
    /// Kept only for the daily peak, not for projections.
    pub history_only: bool,
}

/// Date, provider and window of a daily row.
pub type DailyKey = (Day, String, String);

#[derive(Clone, Debug, PartialEq)]
pub struct Daily {
    pub day: Day,
    pub provider: String,
    pub window: String,
    pub peak: f64,
    pub count: i128,
    pub last_capture: Option<f64>,
    pub tail: Option<Tail>,
}

/// Recent capture times. `floor` is an inclusive replay limit, not necessarily a known sample.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tail {
    floor: Option<f64>,
    captures: Vec<f64>,
}

impl Tail {
    fn contains(&self, stamp: f64) -> bool {
        self.floor == Some(stamp) || self.captures.contains(&stamp)
    }

    fn read(value: &Value, last_capture: f64) -> Option<Self> {
        let items = value.as_array().filter(|items| (2..=CAPTURE_TAIL_SIZE + 1).contains(&items.len()))?;
        let captures: Vec<f64> = items[1..].iter().map(plain_number).collect::<Option<_>>()?;
        let floor = if items[0].is_null() { None } else { Some(plain_number(&items[0])?) };
        let ordered: Vec<f64> = floor.iter().chain(&captures).copied().collect();
        let valid = ordered.windows(2).all(|pair| pair[0] < pair[1]) && captures.last() == Some(&last_capture);
        valid.then_some(Self { floor, captures })
    }
}

fn is_plain_key(key: &str) -> bool {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut bytes = key.bytes();
    key.len() <= 128 && bytes.next().is_some_and(word) && bytes.all(|b| word(b) || b".:/+-".contains(&b))
}

/// Adapter-supplied identifiers may be dynamic, so free text and account identifiers are excluded.
pub fn window_key(window: &str, pool: Option<&str>) -> Option<String> {
    let key = match pool {
        Some(pool) if pool != "main" => format!("{pool}/{window}"),
        _ => window.to_owned(),
    };
    is_plain_key(&key).then_some(key)
}

fn is_valid_series(window: &str) -> bool {
    let digest = |text: &str| text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    window.split_once('~').map_or_else(|| is_plain_key(window), |(base, suffix)| is_plain_key(base) && digest(suffix))
}

pub fn local_day(stamp: f64) -> Option<Day> {
    Some(Stamp::from_epoch(stamp)?.local()?.day())
}

pub fn first_day(today: Day) -> Day {
    Day(today.0 - HISTORY_DAYS + 1)
}

impl Daily {
    /// Read only the fields used for history from a stored daily record.
    pub fn read(row: &Object) -> Option<Self> {
        let day = Day::parse(row.text("date")?)?;
        let provider = row.text("provider").filter(|id| crate::providers::find(id).is_some())?;
        let window = row.text("window").filter(|window| is_valid_series(window))?;
        let peak = number(row.field("peak_used_percent")).filter(|peak| (0.0..=100.0).contains(peak))?;
        let Value::Int(count @ 1..) = *row.field("samples_count") else { return None };
        let last_capture = number(row.field("last_capture"));
        let tail = last_capture.and_then(|last| Tail::read(row.field("capture_tail"), last));
        Some(Self { day, provider: provider.into(), window: window.into(), peak, count, last_capture, tail })
    }

    pub fn key(&self) -> DailyKey {
        (self.day, self.provider.clone(), self.window.clone())
    }

    fn public(&self) -> Object {
        obj! {
            "date" => self.day.iso(), "provider" => &self.provider, "window" => &self.window,
            "peak_used_percent" => self.peak, "samples_count" => self.count, "source" => "quota-samples",
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut row = self.public();
        if let Some(last) = self.last_capture {
            row.set("last_capture", last);
        }
        if let Some(tail) = &self.tail {
            let captures = tail.captures.iter().map(|stamp| Value::from(*stamp));
            row.set("capture_tail", [tail.floor.into()].into_iter().chain(captures).collect::<Vec<Value>>());
        }
        encode(row)
    }

    fn captures(&self) -> Tail {
        // Old rollups have only a high-water mark, so their earlier coverage is unknown.
        self.tail.clone().unwrap_or(Tail { floor: self.last_capture, captures: Vec::new() })
    }
}

pub fn encode(row: Object) -> Vec<u8> {
    (json::compact(&row.into(), true) + "\n").into_bytes()
}

/// Local date and window series of a sample; `None` for identifiers that must not be stored.
pub fn daily_key(sample: &Sample) -> (Option<Day>, Option<String>) {
    let window = canonical_window_id(&sample.provider, &sample.window);
    let pool = sample.pool.as_deref();
    let set = |text: &Option<String>| text.as_deref().is_some_and(|text| !text.is_empty());
    let nested = || window.contains('/') || pool.unwrap_or_default().contains('/');
    let base = window_key(window, pool).map(|base| {
        if set(&sample.limit) || set(&sample.account) || (sample.captured && nested()) {
            let identity = vec![pool.into(), window.into(), sample.limit.clone().into(), sample.account.clone().into()];
            format!("{base}~{}", identity_digest(identity))
        } else {
            base
        }
    });
    (local_day(sample.time), base)
}

/// Add samples to the daily peaks, newest day first.
pub fn fold_samples<'a>(daily: Vec<Daily>, samples: impl IntoIterator<Item = &'a Sample>, today: Day) -> Vec<Daily> {
    let mut rows: BTreeMap<DailyKey, Daily> = daily.into_iter().map(|row| (row.key(), row)).collect();
    for sample in samples {
        let (Some(day), Some(window)) = daily_key(sample) else { continue };
        let known = crate::providers::find(&sample.provider).is_some();
        if !(first_day(today)..=today).contains(&day) || !known || !(0.0..=100.0).contains(&sample.used) {
            continue;
        }
        let key = (day, sample.provider.clone(), window);
        let previous = rows.get(&key);
        let mut last_capture = previous.and_then(|row| row.last_capture);
        let mut tail = previous.and_then(|row| row.tail.clone());
        if sample.captured {
            let stamp = sample.time;
            let known = previous.map(Daily::captures).unwrap_or_default();
            if known.floor.is_some_and(|floor| stamp <= floor) || known.captures.contains(&stamp) {
                continue;
            }
            // A time zone change can move an already stored reading to the next or previous date.
            let beside = [-1, 1].map(|step| (Day(day.0 + step), key.1.clone(), key.2.clone()));
            if beside.iter().filter_map(|key| rows.get(key)).any(|row| row.captures().contains(stamp)) {
                continue;
            }
            let Tail { mut floor, mut captures } = known;
            captures.push(stamp);
            captures.sort_by(f64::total_cmp);
            let extra = captures.len().saturating_sub(CAPTURE_TAIL_SIZE);
            if let Some(dropped) = captures.drain(..extra).next_back() {
                floor = Some(dropped);
            }
            last_capture = captures.last().copied();
            tail = Some(Tail { floor, captures });
        }
        let row = Daily {
            day,
            provider: key.1.clone(),
            window: key.2.clone(),
            peak: previous.map_or(sample.used, |row| row.peak.max(sample.used)),
            count: previous.map_or(0, |row| row.count) + 1,
            last_capture,
            tail,
        };
        rows.insert(key, row);
    }
    rows.into_values().rev().collect()
}

/// Summarize one provider by its highest sampled percentage on each day.
fn summarize<'a>(rows: impl Iterator<Item = &'a Daily>, today: Day) -> Option<Object> {
    let mut peaks: BTreeMap<Day, f64> = BTreeMap::new();
    for row in rows.filter(|row| row.day <= today) {
        let peak = peaks.entry(row.day).or_insert(row.peak);
        *peak = peak.max(row.peak);
    }
    if peaks.len() < 2 {
        return None;
    }
    let days: Vec<Day> = (0..14).map(|back| Day(today.0 - back)).collect();
    let measured: Vec<(Day, f64)> = days.iter().filter_map(|day| Some((*day, *peaks.get(day)?))).collect();
    let highest = measured.iter().copied().reduce(|best, item| if item.1 > best.1 { item } else { best });
    let monday = Day(today.0 - today.weekday());
    let in_days = |from: Day, to: Day| -> Vec<f64> { peaks.range(from..to).map(|(_, peak)| *peak).collect() };
    let this_week = in_days(monday, Day(today.0 + 1));
    let last_week = in_days(Day(monday.0 - 7), monday);
    let average = |values: &[f64]| (!values.is_empty()).then(|| mean(values));

    let (mut current, mut best, mut run) = (0, 0, 0);
    let mut previous = None;
    for day in peaks.iter().filter(|(_, peak)| **peak > 0.0).map(|(day, _)| *day) {
        run = if previous == Some(Day(day.0 - 1)) { run + 1 } else { 1 };
        best = best.max(run);
        if today.0 - day.0 <= 1 {
            current = run;
        }
        previous = Some(day);
    }
    let daily = days.iter().map(|day| obj! { "date" => day.iso(), "used_percent" => peaks.get(day).copied() });
    Some(obj! {
        "as_of" => today.iso(),
        "average" => average(&measured.iter().map(|(_, peak)| *peak).collect::<Vec<_>>()),
        "peak" => highest.map(|(day, peak)| obj! { "date" => day.iso(), "used_percent" => peak }),
        "today" => peaks.get(&today).copied(),
        "current_streak" => current, "best_streak" => best,
        "this_week" => average(&this_week), "last_week" => average(&last_week),
        "this_week_days" => this_week.len(), "last_week_days" => last_week.len(),
        "daily_peaks" => daily.collect::<Vec<_>>(),
    })
}

/// Summaries by provider, in the order the providers first appear.
pub fn summaries(rows: &[Daily], today: Day) -> Object {
    let mut result = Object::new();
    let mut seen: Vec<&str> = Vec::new();
    for row in rows {
        if seen.contains(&row.provider.as_str()) {
            continue;
        }
        seen.push(&row.provider);
        if let Some(summary) = summarize(rows.iter().filter(|other| other.provider == row.provider), today) {
            result.set(&row.provider, summary);
        }
    }
    result
}

fn hmac_sha256(key: &[u8; 32], message: &[u8]) -> [u8; 32] {
    let pad = |byte: u8| {
        let mut block = [byte; 64];
        block.iter_mut().zip(key).for_each(|(pad, key)| *pad ^= key);
        block
    };
    let inner = Sha256::new().chain_update(pad(0x36)).chain_update(message).finalize();
    Sha256::new().chain_update(pad(0x5c)).chain_update(inner).finalize().into()
}

/// Replace window names with keyed digests that stay the same between exports.
fn hide_windows(rows: &mut [Daily]) -> io::Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let path = data_path("history-export.key");
    let _lock = lock(&path)?;
    let key = match std::fs::read(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let key = random_bytes::<32>()?;
            atomic_write(&path, &key)?;
            key
        }
        result => result?.try_into().map_err(|_| io::Error::other("Invalid quota history export key"))?,
    };
    let mut hidden: HashMap<String, String> = HashMap::new();
    for row in rows {
        let name = format!("{}/{}", row.provider, row.window);
        let digest = |name: &String| format!("quota-{}", hex(&hmac_sha256(&key, name.as_bytes())));
        row.window = hidden.entry(name).or_insert_with_key(digest).clone();
    }
    Ok(())
}

/// Identifiers cannot contain characters that need CSV quoting, but could read as formulas.
fn csv_cell(value: &Value) -> String {
    match value.as_str() {
        Some(text) if text.starts_with(['=', '+', '-', '@']) => format!("'{text}"),
        Some(text) => text.to_owned(),
        None => json::dumps(value),
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Format {
    Csv,
    Json,
}

/// The export text, or nothing when it was saved to `out`.
pub fn export_history(mut rows: Vec<Daily>, format: Format, out: Option<&Path>) -> io::Result<Option<String>> {
    if setting_enabled(&desktop_settings(), "privacy", "hide_account") {
        hide_windows(&mut rows)?;
    }
    let rows: Vec<Object> = rows.iter().map(Daily::public).collect();
    let text = match format {
        Format::Json => json::render(&rows.into(), json::Style { ascii: true, compact: false, indent: true }) + "\n",
        Format::Csv => {
            let mut text = "date,provider,window,peak_used_percent,samples_count,source\r\n".to_owned();
            for row in &rows {
                debug_assert!(row.values().all(|value| is_number(value) || value.as_str().is_some()));
                text += &row.values().map(csv_cell).collect::<Vec<_>>().join(",");
                text += "\r\n";
            }
            text
        }
    };
    match out {
        Some(path) => atomic_write(path, text.as_bytes()).map(|()| None),
        None => Ok(Some(text)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(time: f64, used: f64) -> Sample {
        Sample {
            time,
            provider: "codex".into(),
            window: "primary".into(),
            used,
            reset: None,
            pool: None,
            limit: None,
            account: None,
            captured: true,
            history_only: false,
        }
    }

    #[test]
    fn ignores_replayed_captures() {
        let base = 1_790_000_000.0;
        let today = local_day(base).unwrap();
        let rows = fold_samples(Vec::new(), &[sample(base, 10.0), sample(base, 90.0), sample(base + 1.0, 20.0)], today);
        assert_eq!((rows[0].peak, rows[0].count), (20.0, 2));
        let again = fold_samples(rows.clone(), &[sample(base, 99.0)], today);
        assert_eq!(again, rows);
    }

    #[test]
    fn computes_hmac() {
        let expected = "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7";
        let mut key = [0; 32];
        key[..20].fill(0x0b);
        assert_eq!(hex(&hmac_sha256(&key, b"Hi There")), expected);
    }
}
