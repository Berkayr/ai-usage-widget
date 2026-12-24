//! Aware timestamps with microsecond precision and the ISO 8601 forms stored files use.
use chrono::{Offset, TimeZone};
use std::fmt::Write;

const DAY_US: i64 = 86_400_000_000;
const MINUTE_US: i64 = 60_000_000;
/// First and last instants of years 1 through 9999.
const MIN_US: i64 = -62_135_596_800_000_000;
const MAX_US: i64 = 253_402_300_799_999_999;

/// A calendar day, counted from 1970-01-01.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Day(pub i64);

impl Day {
    pub const MIN: Day = Day(-719_162);
    pub const MAX: Day = Day(2_932_896);

    pub fn from_civil(year: i64, month: i64, day: i64) -> Option<Self> {
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let length = match month {
            2 => 28 + i64::from(leap),
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => return None,
        };
        if !(1..=9999).contains(&year) || !(1..=length).contains(&day) {
            return None;
        }
        let shifted = if month <= 2 { year - 1 } else { year };
        let era = shifted.div_euclid(400);
        let of_era = shifted.rem_euclid(400);
        let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
        Some(Day(era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468))
    }

    pub fn civil(self) -> (i64, i64, i64) {
        let shifted = self.0 + 719_468;
        let era = shifted.div_euclid(146_097);
        let of_era = shifted.rem_euclid(146_097);
        let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year + year / 4 - year / 100);
        let part = (5 * of_year + 2) / 153;
        let month = if part < 10 { part + 3 } else { part - 9 };
        (year + era * 400 + i64::from(month <= 2), month, of_year - (153 * part + 2) / 5 + 1)
    }

    /// Monday is 0.
    pub fn weekday(self) -> i64 {
        (self.0 + 3).rem_euclid(7)
    }

    pub fn iso(self) -> String {
        let (year, month, day) = self.civil();
        format!("{year:04}-{month:02}-{day:02}")
    }

    /// Calendar (`2026-01-31`, `20260131`) and week (`2026-W05-6`) dates.
    pub fn parse(text: &str) -> Option<Self> {
        if !text.is_ascii() || text.len() < 7 {
            return None;
        }
        let year = digits(text, 0, 4)?;
        let dashed = text.as_bytes()[4] == b'-';
        let at = 4 + usize::from(dashed);
        if text.as_bytes().get(at) != Some(&b'W') {
            let (month, day) = if dashed {
                (text.len() == 10 && text.as_bytes()[7] == b'-').then_some(())?;
                (digits(text, 5, 2)?, digits(text, 8, 2)?)
            } else {
                (text.len() == 8).then_some(())?;
                (digits(text, 4, 2)?, digits(text, 6, 2)?)
            };
            return Self::from_civil(year, month, day);
        }
        let week = digits(text, at + 1, 2)?;
        let rest = &text[at + 3..];
        let weekday = match (rest.len(), dashed) {
            (0, _) => 1,
            (2, true) if rest.starts_with('-') => digits(rest, 1, 1)?,
            (1, false) => digits(rest, 0, 1)?,
            _ => return None,
        };
        Self::from_week(year, week, weekday)
    }

    fn from_week(year: i64, week: i64, weekday: i64) -> Option<Self> {
        let first = Self::from_civil(year, 1, 1)?;
        let leap = Self::from_civil(year, 2, 29).is_some();
        let long = first.weekday() == 3 || (first.weekday() == 2 && leap);
        if !(1..=52 + i64::from(long)).contains(&week) || !(1..=7).contains(&weekday) {
            return None;
        }
        let monday = Day(first.0 + 3 - Day(first.0 + 3).weekday());
        let day = Day(monday.0 + (week - 1) * 7 + weekday - 1);
        (Self::MIN..=Self::MAX).contains(&day).then_some(day)
    }
}

fn digits(text: &str, start: usize, length: usize) -> Option<i64> {
    let part = text.get(start..start + length)?;
    part.bytes().all(|b| b.is_ascii_digit()).then(|| part.parse().ok())?
}

/// An instant plus the UTC offset it is displayed in. Comparisons use the instant only.
#[derive(Clone, Copy, Debug)]
pub struct Stamp {
    us: i64,
    offset: i64,
}

impl PartialEq for Stamp {
    fn eq(&self, other: &Self) -> bool {
        self.us == other.us
    }
}
impl Eq for Stamp {}
impl PartialOrd for Stamp {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Stamp {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.us.cmp(&other.us)
    }
}

impl Stamp {
    fn new(us: i64, offset: i64) -> Option<Self> {
        (MIN_US..=MAX_US).contains(&us.checked_add(offset)?).then_some(Self { us, offset })
    }

    pub fn now() -> Self {
        Self { us: clock_us(), offset: 0 }
    }

    /// UTC time from epoch seconds, rounded to microseconds with ties to even.
    pub fn from_epoch(seconds: f64) -> Option<Self> {
        if !seconds.is_finite() || seconds.abs() > 1e12 {
            return None;
        }
        let whole = seconds.trunc();
        let fraction = ((seconds - whole) * 1e6).round_ties_even();
        Self::new(whole as i64 * 1_000_000 + fraction as i64, 0)
    }

    pub fn epoch(self) -> f64 {
        self.us as f64 / 1e6
    }
    /// Seconds from `earlier` to this instant.
    pub fn since(self, earlier: Self) -> f64 {
        (self.us - earlier.us) as f64 / 1e6
    }
    pub fn plus_us(self, us: i64) -> Option<Self> {
        Self::new(self.us.checked_add(us)?, self.offset)
    }
    pub fn plus_minutes(self, minutes: f64) -> Option<Self> {
        let part = (minutes.fract() * MINUTE_US as f64).round_ties_even() as i64;
        self.plus_us((minutes.trunc() as i64).checked_mul(MINUTE_US)?.checked_add(part)?)
    }
    /// The first whole `period` after this instant that is later than `now`.
    pub fn roll_past(self, now: Self, period_minutes: i64) -> Option<Self> {
        let period = period_minutes.checked_mul(MINUTE_US)?;
        let count = (now.us - self.us).div_euclid(period) + 1;
        self.plus_us(count.checked_mul(period)?)
    }

    pub fn utc(self) -> Self {
        Self { us: self.us, offset: 0 }
    }
    /// The same instant in the computer's time zone.
    pub fn local(self) -> Option<Self> {
        let utc = chrono::DateTime::from_timestamp_micros(self.us)?.naive_utc();
        let offset = chrono::Local.offset_from_utc_datetime(&utc).fix().local_minus_utc();
        Self::new(self.us, i64::from(offset) * 1_000_000)
    }
    /// The start of a local calendar day.
    pub fn local_midnight(day: Day) -> Option<Self> {
        let guess = Self::new(day.0.checked_mul(DAY_US)?, 0)?.local()?;
        // The offset can differ between UTC midnight and local midnight.
        let first = Self::new(guess.us - guess.offset, 0)?.local()?;
        Self::new(day.0 * DAY_US - first.offset, 0)?.local()
    }

    fn wall(self) -> i64 {
        self.us + self.offset
    }
    pub fn day(self) -> Day {
        Day(self.wall().div_euclid(DAY_US))
    }
    /// Minutes since midnight.
    pub fn minute_of_day(self) -> i64 {
        self.wall().rem_euclid(DAY_US) / MINUTE_US
    }
    pub fn hour(self) -> usize {
        (self.minute_of_day() / 60) as usize
    }
    pub fn same_offset(self, other: Self) -> bool {
        self.offset == other.offset
    }

    /// `+0100`
    pub fn offset_text(self) -> String {
        let minutes = self.offset.abs() / MINUTE_US;
        format!("{}{:02}{:02}", if self.offset < 0 { '-' } else { '+' }, minutes / 60, minutes % 60)
    }

    pub fn iso(self) -> String {
        let of_day = self.wall().rem_euclid(DAY_US);
        let seconds = of_day / 1_000_000;
        let mut out = format!("{}T{:02}:{:02}:{:02}", self.day().iso(), seconds / 3600, seconds / 60 % 60, seconds % 60);
        if of_day % 1_000_000 != 0 {
            let _ = write!(out, ".{:06}", of_day % 1_000_000);
        }
        let offset = self.offset.abs() / 1_000_000;
        let _ = write!(out, "{}{:02}:{:02}", if self.offset < 0 { '-' } else { '+' }, offset / 3600, offset / 60 % 60);
        if offset % 60 != 0 {
            let _ = write!(out, ":{:02}", offset % 60);
        }
        out
    }

    /// Parse an ISO 8601 date and time; text without an offset is UTC.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.replace('Z', "+00:00");
        let split = date_length(&text)?;
        let day = Day::parse(text.get(..split)?)?;
        let mut rest = text[split..].chars();
        rest.next();
        let (of_day, offset) = parse_time(rest.as_str())?;
        let wall = day.0 * DAY_US + of_day;
        (MIN_US..=MAX_US).contains(&wall).then_some(Self { us: wall - offset, offset })
    }

    /// Whether the text names its own UTC offset.
    pub fn has_offset(text: &str) -> bool {
        text.get(10..).is_some_and(|rest| rest.contains(['Z', '+', '-']))
    }

    /// Normalize to UTC; fails when the instant falls outside the representable years.
    pub fn checked_utc(self) -> Option<Self> {
        Self::new(self.us, 0)
    }
}

fn date_length(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.len() < 7 {
        return None;
    }
    let digit = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_digit);
    let length = if bytes[4] == b'-' {
        match bytes.get(5) {
            Some(b'W') if bytes.get(8) == Some(&b'-') && !(digit(9) && digit(10)) => 10,
            Some(b'W') => 8,
            _ => 10,
        }
    } else if bytes[4] == b'W' {
        let run = (7..bytes.len()).take_while(|&i| digit(i)).count();
        if run < 2 { 7 + run } else { 7 + run % 2 }
    } else {
        8
    };
    Some(length.min(bytes.len()))
}

/// Microseconds since midnight and the UTC offset in microseconds.
fn parse_time(text: &str) -> Option<(i64, i64)> {
    if text.is_empty() {
        return Some((0, 0));
    }
    let zone = text.find(['+', '-']);
    let clock = parse_clock(&text[..zone.unwrap_or(text.len())])?;
    let midnight = clock == DAY_US;
    if clock > DAY_US {
        return None;
    }
    let Some(zone) = zone else { return Some((clock, 0)) };
    let offset = parse_clock(&text[zone + 1..])?;
    if offset >= DAY_US || (midnight && offset >= DAY_US) {
        return None;
    }
    Some((clock, if text.as_bytes()[zone] == b'-' { -offset } else { offset }))
}

fn parse_clock(text: &str) -> Option<i64> {
    let text = text.is_ascii().then_some(text)?;
    let (main, fraction) = match text.find(['.', ',']) {
        Some(at) => (&text[..at], Some(&text[at + 1..])),
        None => (text, None),
    };
    let extended = main.as_bytes().get(2) == Some(&b':');
    let step = 2 + usize::from(extended);
    let count = (main.len() + usize::from(extended)) / step;
    if !(1..=3).contains(&count) || count * step - usize::from(extended) != main.len() {
        return None;
    }
    let mut parts = [0; 3];
    for (i, part) in parts.iter_mut().enumerate().take(count) {
        if extended && i > 0 && main.as_bytes()[i * step - 1] != b':' {
            return None;
        }
        *part = digits(main, i * step, 2)?;
    }
    let micros = match fraction {
        None => 0,
        Some(f) if count == 3 && !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()) => {
            format!("{:0<6}", &f[..f.len().min(6)]).parse().ok()?
        }
        Some(_) => return None,
    };
    let [hour, minute, second] = parts;
    let whole_day = hour == 24 && minute == 0 && second == 0 && micros == 0;
    if (hour > 23 && !whole_day) || minute > 59 || second > 59 {
        return None;
    }
    Some(((hour * 60 + minute) * 60 + second) * 1_000_000 + micros)
}

fn clock_us() -> i64 {
    #[cfg(feature = "test-hooks")]
    if let Some(fixed) = std::env::var("QUOTACORE_TEST_NOW").ok().and_then(|v| v.parse::<f64>().ok()) {
        return (fixed * 1e6) as i64;
    }
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_micros() as i64)
}

/// Seconds since the epoch.
pub fn epoch_now() -> f64 {
    Stamp::now().epoch()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_prints_iso_forms() {
        for (text, expected) in [
            ("2026-10-06T12:30:00Z", "2026-10-06T12:30:00+00:00"),
            ("2026-10-06T12:30:00.5+02:00", "2026-10-06T12:30:00.500000+02:00"),
            ("2026-10-06", "2026-10-06T00:00:00+00:00"),
            ("20261006T1230", "2026-10-06T12:30:00+00:00"),
            ("2026-W41-2 08", "2026-10-06T08:00:00+00:00"),
            ("2026-10-06T12:30:00.123456789-0330", "2026-10-06T12:30:00.123456-03:30"),
        ] {
            assert_eq!(Stamp::parse(text).map(Stamp::iso).as_deref(), Some(expected), "{text}");
        }
        for text in ["", "soon", "2026-13-01", "2026-02-29", "2026-10-06T25:00", "2026-10-06T12:3", "2026-10-06T12:30:00+25:00"] {
            assert!(Stamp::parse(text).is_none(), "{text}");
        }
    }

    #[test]
    fn days_round_trip() {
        for day in [Day::MIN, Day(-1), Day(0), Day(20_000), Day::MAX] {
            assert_eq!(Day::parse(&day.iso()), Some(day));
        }
        assert_eq!(Day(0).weekday(), 3);
    }
}
