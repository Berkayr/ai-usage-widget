//! The private rolling store of quota observations and daily peaks.
use crate::json::{self, Object, Value};
use crate::obj;
use crate::paths::{atomic_write, data_path, lock};
use crate::quota_history::{
    Daily, DailyKey, HISTORY_DAYS, Sample, daily_key, encode, first_day, fold_samples, local_day, window_key,
};
use crate::schema::{account_key, canonical_window_id, identity_digest};
use crate::time::{Day, Stamp};
use crate::value::{first_truthy, plain_number, truthy};
use std::collections::{HashMap, HashSet};
use std::io::{self, ErrorKind};

pub const SAMPLE_FILE: &str = "usage-samples.jsonl";
pub const RECENT_AGE: f64 = 90.0 * 60.0;
const MAX_BYTES: usize = 512 * 1024;
const MAX_DAILY_BYTES: usize = 512 * 1024;
const MAX_AGE: f64 = 8.0 * 86400.0;

/// Identifies one quota window of one account across snapshots and samples.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct SeriesKey {
    provider: Option<String>,
    pool: String,
    window: Option<String>,
    account: Option<String>,
}

impl SeriesKey {
    fn new(
        provider: Option<&str>,
        window: Option<&str>,
        pool: Option<&str>,
        limit: Option<String>,
        account: Option<String>,
    ) -> Self {
        let canonical = || window.map(|window| canonical_window_id(provider.unwrap_or_default(), window).to_owned());
        Self {
            provider: provider.map(str::to_owned),
            pool: pool.filter(|pool| !pool.is_empty()).unwrap_or("main").to_owned(),
            window: limit.filter(|limit| !limit.is_empty()).or_else(canonical),
            account,
        }
    }
    pub fn of_row(provider: &Object, row: &Object) -> Self {
        let pool = row.field("pool").text("id");
        Self::new(provider.text("id"), row.text("id"), pool, limit_digest(row), account_key(provider))
    }
    pub fn of_sample(sample: &Sample) -> Self {
        let Sample { provider, window, pool, limit, account, .. } = sample;
        Self::new(Some(provider), Some(window), pool.as_deref(), limit.clone(), account.clone())
    }
}

fn limit_digest(row: &Object) -> Option<String> {
    row.text("limit_identity").filter(|identity| !identity.is_empty()).map(|identity| identity_digest(vec![identity.into()]))
}

/// A time stored as non-empty text; other types are not times.
pub fn date(value: &Value) -> Option<Stamp> {
    Stamp::parse(value.as_str()?)
}

/// When a row was measured; `now` is for legacy records without a capture time.
pub fn capture(provider: &Object, row: &Object, now: Option<Stamp>) -> Option<Stamp> {
    if let Some(value) = row.get("captured_at") {
        return date(value);
    }
    let last = provider.field("last_success_at");
    match first_truthy([provider.field("captured_at")]).unwrap_or(last) {
        Value::Null => now,
        value => date(value),
    }
}

fn read_sample(row: &Object) -> Option<Sample> {
    let optional = |key: &str| match row.field(key) {
        Value::Null => Some(None),
        Value::Str(text) => Some(Some(text.clone())),
        _ => None,
    };
    let reset = row.text("r").filter(|text| Stamp::parse(text).is_some());
    if reset.is_none() && !(row.field("history_only").is_true() && row.field("r").is_null()) {
        return None;
    }
    Some(Sample {
        time: plain_number(row.field("t"))?,
        provider: row.text("p")?.to_owned(),
        window: row.text("w")?.to_owned(),
        used: plain_number(row.field("u"))?,
        reset: reset.map(str::to_owned),
        pool: optional("pool")?,
        limit: optional("limit")?,
        account: optional("account_key")?,
        captured: truthy(row.field("captured")),
        history_only: truthy(row.field("history_only")),
    })
}

fn encode_sample(sample: &Sample) -> Vec<u8> {
    let mut row = obj! {
        "t" => sample.time, "p" => &sample.provider, "w" => &sample.window, "u" => sample.used,
        "r" => sample.reset.clone(),
    };
    for (key, value) in [("account_key", &sample.account), ("limit", &sample.limit)] {
        if let Some(value) = value {
            row.set(key, value);
        }
    }
    if sample.captured {
        row.set("captured", true);
    }
    if let Some(pool) = &sample.pool {
        row.set("pool", pool);
    }
    if sample.history_only {
        row.set("history_only", true);
    }
    encode(row)
}

/// A sample with the exact line it is stored as.
type Stored = (Sample, Vec<u8>);

/// Valid samples since `cutoff` and daily rows between the given days.
fn parse_store(bytes: &[u8], cutoff: f64, days: (Day, Day), strict: bool) -> io::Result<(Vec<Stored>, Vec<Daily>)> {
    let (mut samples, mut daily) = (Vec::new(), Vec::new());
    for (index, raw) in bytes.split(|b| *b == b'\n').enumerate() {
        let row = json::parse_bytes(raw).ok();
        let row = row.as_ref().and_then(Value::as_object);
        let blank = raw.iter().all(|b| b" \t\r\n".contains(b));
        let valid = match row {
            None => blank,
            Some(row) if row.contains("date") => {
                let read = Daily::read(row);
                let valid = read.is_some();
                daily.extend(read.filter(|row| (days.0..=days.1).contains(&row.day)));
                valid
            }
            Some(row) => {
                let read = read_sample(row);
                let valid = read.is_some();
                if let Some(sample) = read.filter(|sample| sample.time >= cutoff) {
                    let end = raw.iter().rposition(|b| *b != b'\r').map_or(0, |last| last + 1);
                    samples.push((sample, [&raw[..end], b"\n"].concat()));
                }
                valid
            }
        };
        if strict && !valid {
            return Err(io::Error::other(format!("Malformed quota history at line {}", index + 1)));
        }
    }
    Ok((samples, daily))
}

fn read_file() -> io::Result<Vec<u8>> {
    match std::fs::read(data_path(SAMPLE_FILE)) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        result => result,
    }
}

/// Recent samples, or `None` when the store cannot be read.
pub fn read_samples(now: Stamp) -> Option<Vec<Sample>> {
    let (samples, _) = parse_store(&read_file().ok()?, now.epoch() - RECENT_AGE, (Day::MIN, Day::MIN), false).ok()?;
    Some(samples.into_iter().map(|(sample, _)| sample).filter(|sample| !sample.history_only).collect())
}

fn by_time<'a>(samples: impl Iterator<Item = &'a Stored>) -> Vec<&'a Sample> {
    let mut samples: Vec<&Sample> = samples.map(|(sample, _)| sample).collect();
    samples.sort_by(|a, b| a.time.total_cmp(&b.time));
    samples
}

/// Daily data; strict reads for an export reject malformed source lines.
pub fn read_daily_quota(now: Stamp, strict: bool) -> io::Result<Vec<Daily>> {
    let stamp = now.epoch();
    let today = local_day(stamp).unwrap_or(now.day());
    let (samples, daily) = parse_store(&read_file()?, stamp - MAX_AGE, (first_day(today), today), strict)?;
    if !daily.is_empty() {
        return Ok(daily);
    }
    Ok(fold_samples(Vec::new(), by_time(samples.iter().filter(|(sample, _)| sample.time <= stamp)), today))
}

/// The newest rows that fit in the limit; `lines` starts with the newest.
fn retained<T>(lines: impl Iterator<Item = (T, Vec<u8>)>, limit: usize) -> Vec<(T, Vec<u8>)> {
    let mut size = 0;
    lines
        .take_while(|(_, raw)| {
            size += raw.len();
            size <= limit
        })
        .collect()
}

fn observe(provider: &Object, id: &str, window: &Object, now: Stamp) -> Option<Sample> {
    let (window_id, used) = (window.text("id")?, plain_number(window.field("used_percent"))?);
    let captured = capture(provider, window, Some(now))?;
    let age = now.since(captured);
    if truthy(window.field("stale")) || truthy(window.field("estimated")) || !(0.0..=HISTORY_DAYS as f64 * 86400.0).contains(&age)
    {
        return None;
    }
    let pool = window.field("pool").text("id");
    let storable = window_key(window_id, pool).is_some();
    let reset = window.text("resets_at").filter(|reset| Stamp::parse(reset).is_some());
    let history_only = truthy(window.field("hidden_by_default")) || reset.is_none();
    if history_only && (!storable || !(0.0..=100.0).contains(&used)) {
        return None;
    }
    let has_capture =
        window.contains("captured_at") || truthy(provider.field("captured_at")) || truthy(provider.field("last_success_at"));
    Some(Sample {
        time: captured.epoch(),
        provider: id.to_owned(),
        window: window_id.to_owned(),
        used,
        reset: reset.map(str::to_owned),
        pool: pool.filter(|pool| *pool != "main" && storable).map(str::to_owned),
        limit: limit_digest(window),
        account: account_key(provider),
        captured: has_capture,
        history_only,
    })
}

fn observations(providers: &Value, now: Stamp) -> Vec<Sample> {
    let fresh = providers.objects().filter(|p| p.text("state") == Some("OK") && !truthy(p.field("stale")));
    fresh
        .filter_map(|provider| Some((provider, provider.text("id")?)))
        .flat_map(|(provider, id)| provider.field("windows").objects().filter_map(move |w| observe(provider, id, w, now)))
        .collect()
}

/// Exact comparison key; both zeros are the same reading.
fn bits(value: f64) -> u64 {
    (value + 0.0).to_bits()
}

/// Splits new observations into rows to store and rows that only count toward the daily peak.
struct Intake {
    recent: HashSet<(SeriesKey, u64, Option<String>)>,
    captures: HashSet<(SeriesKey, u64)>,
    captured_through: HashMap<DailyKey, f64>,
    added: Vec<Stored>,
    daily: Vec<Sample>,
}

impl Intake {
    fn new(samples: &[Stored], daily: &[Daily], stamp: f64, today: Day) -> Self {
        let samples = || samples.iter().map(|(sample, _)| sample);
        let is_recent = |s: &&Sample| (0.0..60.0).contains(&(stamp - s.time)) && local_day(s.time) == Some(today);
        Self {
            recent: samples().filter(is_recent).map(|s| (SeriesKey::of_sample(s), bits(s.used), s.reset.clone())).collect(),
            captures: samples().map(|s| (SeriesKey::of_sample(s), bits(s.time))).collect(),
            captured_through: daily.iter().filter_map(|row| Some((row.key(), row.last_capture?))).collect(),
            added: Vec::new(),
            daily: Vec::new(),
        }
    }

    fn accept(&mut self, sample: Sample, stamp: f64) {
        let series = SeriesKey::of_sample(&sample);
        let key = (series.clone(), bits(sample.used), sample.reset.clone());
        if sample.captured {
            let capture = (series, bits(sample.time));
            if self.captures.contains(&capture) {
                return;
            }
            let (day, window) = daily_key(&sample);
            let daily = day.zip(window).map(|(day, window)| (day, sample.provider.clone(), window));
            if daily.as_ref().and_then(|daily| self.captured_through.get(daily)).is_some_and(|last| sample.time <= *last) {
                // The daily rollup can prove recent novelty even when the raw row is gone.
                if stamp - RECENT_AGE <= sample.time {
                    self.daily.push(sample);
                }
                return;
            }
            self.captures.insert(capture);
            if let Some(daily) = daily {
                self.captured_through.insert(daily, sample.time);
            }
        } else if self.recent.contains(&key) {
            return;
        }
        let raw = encode_sample(&sample);
        if raw.len() <= MAX_BYTES {
            self.daily.push(sample.clone());
            self.added.push((sample, raw));
            self.recent.insert(key);
        }
    }
}

fn update(providers: &Value, now: Stamp) -> io::Result<(Vec<Sample>, Vec<Daily>)> {
    let stamp = now.epoch();
    let today = local_day(stamp).ok_or(ErrorKind::InvalidData)?;
    let incoming = observations(providers, now);
    let path = data_path(SAMPLE_FILE);
    if incoming.is_empty() && !path.exists() {
        return Ok((Vec::new(), Vec::new()));
    }
    let _lock = lock(&path)?;
    let stored = read_file()?;
    let (old_samples, old_daily) = parse_store(&stored, stamp - MAX_AGE, (first_day(today), Day::MAX), false)?;
    let mut intake = Intake::new(&old_samples, &old_daily, stamp, today);
    incoming.into_iter().for_each(|sample| intake.accept(sample, stamp));

    let backfill =
        if old_daily.is_empty() { by_time(old_samples.iter().filter(|(sample, _)| sample.time <= stamp)) } else { Vec::new() };
    let mut daily = fold_samples(old_daily, backfill.into_iter().chain(&intake.daily), today);
    for row in daily.iter_mut().filter(|row| row.last_capture.is_some_and(|last| last < stamp - RECENT_AGE)) {
        row.tail = None;
    }
    let keep = |s: &Sample| stamp - MAX_AGE <= s.time && (!s.history_only || stamp - s.time < 60.0);
    let mut samples: Vec<Stored> = old_samples.into_iter().chain(intake.added).filter(|(sample, _)| keep(sample)).collect();
    samples.sort_by(|(a, _), (b, _)| a.time.total_cmp(&b.time));
    let mut samples = retained(samples.into_iter().rev(), MAX_BYTES);
    samples.reverse();
    let daily = retained(
        daily.into_iter().map(|row| {
            let raw = row.encode();
            (row, raw)
        }),
        MAX_DAILY_BYTES,
    );
    let lines = samples.iter().map(|(_, raw)| raw).chain(daily.iter().map(|(_, raw)| raw));
    let content: Vec<u8> = lines.flatten().copied().collect();
    if content != stored {
        atomic_write(&path, &content)?;
    }
    let recent = samples.into_iter().map(|(sample, _)| sample);
    let recent = recent.filter(|s| (stamp - RECENT_AGE..=stamp).contains(&s.time) && !s.history_only);
    Ok((recent.collect(), daily.into_iter().map(|(row, _)| row).collect()))
}

/// Prune and append under one lock. Sampling must not interrupt a snapshot write, so errors give no samples.
pub fn append_observations(providers: &Value, now: Stamp) -> (Option<Vec<Sample>>, Vec<Daily>) {
    update(providers, now).map_or_else(|_| (None, Vec::new()), |(samples, daily)| (Some(samples), daily))
}
