//! Token history: days, totals and how numbers are written, as in `history.js`.

use std::collections::{BTreeSet, HashMap};

use quotacore::json::{Object, Value};
use quotacore::time::{Day, Stamp};
use quotacore::value::{plain_number, truthy};

/// The tokens of one day.
#[derive(Clone)]
pub struct Row {
    pub day: Day,
    /// None when nothing is known about the day.
    pub tokens: Option<f64>,
    /// Counted on this computer, although the rest is for the account.
    pub is_local: bool,
    pub is_partial: bool,
    pub cost: Option<f64>,
    /// Tokens without a known price; None when that was not recorded.
    pub unpriced: Option<f64>,
    /// The tokens of each tool or computer.
    pub parts: Vec<f64>,
}

/// The moment and its date on this computer's clock.
#[derive(Clone, Copy)]
pub struct Now {
    pub day: Day,
    pub hour: usize,
}

impl Now {
    pub fn of(now: Stamp) -> Self {
        let now = now.local().unwrap_or(now);
        Self { day: now.day(), hour: now.hour() }
    }
}

pub fn positive(value: &Value) -> f64 {
    plain_number(value).filter(|number| *number > 0.0).unwrap_or(0.0)
}

fn count(value: &Value) -> Option<f64> {
    plain_number(value).filter(|count| *count >= 0.0)
}

pub fn is_scope(history: &Object, scope: &str) -> bool {
    history.text("scope") == Some(scope)
}

/// The token history of a provider, if it has one.
pub fn history_of(provider: &Object) -> Option<&Object> {
    let history = provider.field("history").as_object()?;
    let is_known = is_scope(history, "local") || is_scope(history, "account");
    (is_known && history.field("daily").as_array().is_some()).then_some(history)
}

/// The last days, oldest first, with the parts of these computers.
pub fn rows(history: &Object, days: usize, today: Day, machines: &[&str]) -> Vec<Row> {
    let mut entries: HashMap<&str, Option<&Object>> = HashMap::new();
    for entry in history.field("daily").objects() {
        let Some(date) = entry.text("date") else { continue };
        if entry.get("tokens").is_some_and(Value::is_null) || count(entry.field("tokens")).is_some() {
            entries.insert(date, Some(entry));
        } else {
            entries.entry(date).or_insert(None);
        }
    }
    let is_gap_unknown = is_scope(history, "account") || truthy(history.field("missing_days_unknown"));
    let days = (0..days as i64).rev().map(|back| Day(today.0 - back));
    days.map(|day| {
        let found = entries.get(day.iso().as_str()).copied();
        let entry = found.flatten();
        let field = |key: &str| entry.map_or(&Value::Null, |entry| entry.field(key));
        let by_machine = field("by_machine");
        Row {
            day,
            tokens: match found {
                Some(_) => count(field("tokens")),
                None => (!is_gap_unknown).then_some(0.0),
            },
            is_local: field("source").as_str() == Some("local"),
            is_partial: truthy(field("partial")),
            cost: plain_number(field("cost")),
            unpriced: plain_number(field("unpriced_tokens")),
            parts: machines.iter().map(|machine| positive(by_machine.field(machine))).collect(),
        }
    })
    .collect()
}

/// The sum of several tools for each day.
pub fn combined(tools: &[Vec<Row>]) -> Vec<Row> {
    let days = tools.first().map_or(0, Vec::len);
    let sum = |index: usize| {
        let parts: Vec<f64> = tools.iter().map(|rows| rows[index].tokens.unwrap_or(0.0)).collect();
        Row {
            day: tools[0][index].day,
            tokens: tools.iter().any(|rows| rows[index].tokens.is_some()).then(|| parts.iter().sum()),
            is_local: false,
            is_partial: tools.iter().any(|rows| is_partial(&rows[index..=index])),
            cost: None,
            unpriced: None,
            parts,
        }
    };
    (0..days).map(sum).collect()
}

/// Today's tokens by hour. Those of a snapshot from yesterday are not today's.
pub fn hours(history: &Object, now: Now) -> Option<Vec<f64>> {
    let hours = history.field("today_hourly").as_array()?;
    let computed = history.text("computed_at").and_then(Stamp::parse).and_then(Stamp::local);
    let is_old = truthy(history.field("computed_at")) && computed.is_none_or(|at| at.day() != now.day);
    let is_unknown =
        truthy(history.field("missing_days_unknown")) && rows(history, 1, now.day, &[]).iter().all(|row| row.tokens.is_none());
    (!is_old && !is_unknown).then(|| (0..=now.hour).map(|hour| hours.get(hour).map_or(0.0, positive)).collect())
}

/// Computers with a name, once there are several.
pub fn machines(history: &Object, is_wanted: bool) -> Vec<&Object> {
    let machines = named(history, "machines", "id");
    let names: BTreeSet<_> = machines.iter().filter_map(|machine| machine.text("id")).collect();
    if is_wanted && names.len() >= 2 { machines } else { Vec::new() }
}

pub fn named<'a>(history: &'a Object, list: &str, key: &str) -> Vec<&'a Object> {
    let is_named = |row: &&Object| row.text(key).is_some_and(|name| !name.trim().is_empty());
    history.field(list).objects().filter(is_named).collect()
}

pub fn is_partial(rows: &[Row]) -> bool {
    rows.iter().any(|row| row.tokens.is_none() || row.is_partial)
}

pub fn sum(rows: &[Row]) -> f64 {
    rows.iter().filter_map(|row| row.tokens).sum()
}

pub fn total(rows: &[Row]) -> String {
    total_as(rows, short)
}

pub fn total_as(rows: &[Row], write: fn(f64) -> String) -> String {
    if rows.iter().all(|row| row.tokens.is_none()) {
        return "No data".into();
    }
    format!("{}{}", write(sum(rows)), if is_partial(rows) { " · partial" } else { "" })
}

/// Today's total; `history` is None for several tools together.
pub fn today(history: Option<&Object>, today: &Row) -> String {
    let rows = std::slice::from_ref(today);
    match history {
        _ if today.is_local => format!("{} · local only", short(sum(rows))),
        Some(history) if today.tokens.is_none() && truthy(history.field("local")) => "No local records today".into(),
        Some(history) if today.tokens.is_none() && is_scope(history, "account") => "No data yet today".into(),
        _ => total(rows),
    }
}

/// Whose tokens a day counts; None without data.
pub fn row_scope(history: &Object, row: &Row) -> Option<&'static str> {
    row.tokens?;
    match history.text("scope") {
        Some("local") => Some("local"),
        _ if row.is_local => Some("local"),
        Some("account") => Some("account"),
        _ => None,
    }
}

/// Rounds halves up, as JavaScript does.
pub fn fixed(value: f64, digits: usize) -> String {
    let exact = format!("{value:.60}");
    let rest = exact.split_once('.').map_or("", |(_, decimals)| &decimals[digits..]);
    let is_half = rest.trim_end_matches('0') == "5";
    format!("{:.digits$}", if is_half { value.next_up() } else { value })
}

/// Like `fixed`, without zeros at the end.
pub fn rounded(value: f64, digits: usize) -> String {
    let text = fixed(value, digits);
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').into() } else { text }
}

pub fn short(tokens: f64) -> String {
    match tokens {
        1e9.. => format!("{}B", fixed(tokens / 1e9, 2)),
        1e6.. => format!("{}M", rounded(tokens / 1e6, 1)),
        1e3.. => format!("{}K", rounded(tokens / 1e3, 1)),
        _ => tokens.to_string(),
    }
}

/// Every digit, for one day.
pub fn full(tokens: f64) -> String {
    let digits = rounded(tokens, 3);
    let (whole, decimals) = digits.split_once('.').map_or((digits.as_str(), None), |(whole, rest)| (whole, Some(rest)));
    let mut text = String::new();
    for (index, digit) in whole.char_indices() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            text.push(',');
        }
        text.push(digit);
    }
    if let Some(decimals) = decimals {
        text = format!("{text}.{decimals}");
    }
    format!("{text} {}", if tokens == 1.0 { "token" } else { "tokens" })
}

pub fn money(value: f64) -> String {
    format!("${}", fixed(value, if value >= 100.0 { 0 } else { 2 }))
}

pub fn price(rows: &[Row]) -> Option<String> {
    let is_priced = rows.iter().any(|row| row.cost.is_some());
    let value = rows.iter().filter_map(|row| row.cost).filter(|cost| *cost > 0.0).sum();
    is_priced.then(|| format!("≈ {} at API prices{}", money(value), coverage(rows)))
}

fn coverage(rows: &[Row]) -> &'static str {
    let is_used = |row: &Row| row.tokens.is_some_and(|tokens| tokens > 0.0) || row.cost.is_some();
    if rows.iter().any(|row| row.unpriced.is_some_and(|tokens| tokens > 0.0)) {
        " · priced tokens only"
    } else if rows.iter().any(|row| is_used(row) && row.unpriced != Some(0.0)) {
        " · coverage unknown"
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quotacore::json::parse;

    fn object(text: &str) -> Object {
        parse(text).unwrap().as_object().unwrap().clone()
    }

    const TODAY: Day = Day(20_000);

    fn days(scope: &str, more: &str) -> Object {
        let day = |back: i64| Day(TODAY.0 - back).iso();
        object(&format!(
            r#"{{"scope":"{scope}",{more}"daily":[
                {{"date":"{}","tokens":1500,"cost":1.5,"unpriced_tokens":0,"by_machine":{{"a":1000}}}},
                {{"date":"{}","tokens":null}},{{"date":"{}","tokens":-1}}]}}"#,
            day(0),
            day(1),
            day(2)
        ))
    }

    #[test]
    fn numbers_are_written_as_in_the_web_widget() {
        let written = [0.0, 999.0, 1_000.0, 2_250_000.0, 46_930_000.0, 1_005_000_000.0].map(short);
        assert_eq!(written, ["0", "999", "1K", "2.3M", "46.9M", "1.00B"]);
        assert_eq!([1.0, 1_234_567.0].map(full), ["1 token", "1,234,567 tokens"]);
        assert_eq!([0.5, 99.995, 100.5].map(money), ["$0.50", "$100.00", "$101"]);
    }

    #[test]
    fn a_missing_day_is_zero_only_when_every_day_is_recorded() {
        let tokens = |history: &Object| rows(history, 4, TODAY, &["a"]).iter().map(|row| row.tokens).collect::<Vec<_>>();
        assert_eq!(tokens(&days("local", "")), [Some(0.0), None, None, Some(1500.0)]);
        assert_eq!(tokens(&days("account", "")), [None, None, None, Some(1500.0)]);
        assert_eq!(tokens(&days("local", r#""missing_days_unknown":true,"#))[0], None);
        let local = rows(&days("local", ""), 4, TODAY, &["a"]);
        assert_eq!((total(&local).as_str(), local[3].parts[0]), ("1.5K · partial", 1000.0));
        assert_eq!(price(&local).as_deref(), Some("≈ $1.50 at API prices"));
        let both = combined(&[local.clone(), rows(&days("account", ""), 4, TODAY, &[])]);
        assert_eq!((both[3].tokens, both[3].is_partial, both[1].tokens), (Some(3000.0), false, None));
        assert!(both[0].is_partial);
    }

    #[test]
    fn hours_belong_to_the_day_they_were_counted() {
        let now = Now { day: TODAY, hour: 2 };
        assert_eq!(hours(&days("local", r#""today_hourly":[1,2,3,4],"#), now), Some(vec![1.0, 2.0, 3.0]));
        let old = days("local", r#""today_hourly":[1],"computed_at":"2020-01-01T00:00:00+00:00","#);
        assert_eq!(hours(&old, now), None);
        assert_eq!(hours(&days("local", ""), now), None);
    }
}
