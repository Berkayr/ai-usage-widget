//! Limits that the cards leave out: the button that counts them, their list, and reset credits.
//! Follows `limits.js` and `all-limits.js`.

use quotacore::json::{Object, Value};
use quotacore::limit_meters::{RESET_CREDITS, read_limit_meters};
use quotacore::time::Stamp;
use quotacore::value::{nonblank, plain_number};
use slint::{ModelRc, SharedString, VecModel};

use crate::model::{self, level, time};
use crate::providers::{base_id, pool_of};
use crate::sizing::WIDTH;
use crate::{Block, BlockKind, Widget, WidgetShape, providers, shape};

/// The room that the list takes below the cards, in design pixels.
const ROOM: f32 = 180.0;

const DAY: f64 = 86_400.0;

/// Puts the button and its list on the widget, whose cards show `cards`.
pub fn update(widget: &Widget, snapshot: &Object, cards: &[Object], settings: &Object, now: Stamp) {
    let providers = providers::whole(snapshot, settings, now);
    let label = button(&providers, cards, settings);
    let blocks = if label.is_empty() { Vec::new() } else { list(&providers, settings, now) };
    widget.set_limits_label(label);
    widget.set_limits(ModelRc::new(VecModel::from(blocks)));
}

/// Whether the list fits below the cards at this zoom, on a screen with this much height.
pub fn find_room(widget: &Widget, zoom: f32, most: f32) {
    let is_inline = widget.get_is_limits_open() && widget.get_has_limits_room();
    let closed = widget.get_content_height() - if is_inline { ROOM } else { 0.0 };
    let is_wide_enough = WIDTH * zoom >= 300.0 && widget.get_shape() == WidgetShape::Portrait;
    widget.set_has_limits_room(is_wide_enough && !widget.get_has_panel() && (closed + ROOM) * zoom <= most);
    widget.set_is_wide(WIDTH * zoom >= 384.0);
}

struct Pool {
    id: String,
    label: String,
    rows: Vec<Object>,
}

fn choice(settings: &Object, key: &str) -> Option<bool> {
    match settings.field("limitVisibility").field(key) {
        Value::Bool(choice) => Some(*choice),
        _ => None,
    }
}

/// What the settings say about a limit or its pool, if anything.
fn choice_for(settings: &Object, id: &str, row: &Object) -> Option<bool> {
    let of_credits = (row.text("id") == Some(RESET_CREDITS)).then(|| choice(settings, &format!("{id}/reset-credits")));
    of_credits.flatten().or_else(|| choice(settings, &format!("{id}/{}", pool_of(row))))
}

/// The limits of a provider that the settings let the list show.
fn pools(provider: &Object, settings: &Object) -> Vec<Pool> {
    let id = provider.text("id").unwrap_or_default();
    let hidden = settings.field("hiddenProviders").as_array().unwrap_or_default();
    let mut pools: Vec<Pool> = Vec::new();
    for row in read_limit_meters(provider) {
        let pool = pool_of(&row).to_owned();
        let is_hidden = choice_for(settings, id, &row) == Some(false);
        if is_hidden || hidden.iter().any(|entry| entry.as_str() == Some(&format!("{id}~{pool}"))) {
            continue;
        }
        match pools.iter_mut().find(|known| known.id == pool) {
            Some(known) => known.rows.push(row),
            None => {
                let label = nonblank(row.field("pool").field("label")).unwrap_or(&pool).trim().to_owned();
                pools.push(Pool { id: pool, label, rows: vec![row] });
            }
        }
    }
    pools
}

/// The shown limits that are no windows, for the popup of the tray icon.
pub fn balances(provider: &Object, settings: &Object) -> Vec<Object> {
    let id = provider.text("id").unwrap_or_default();
    let shows_extra = settings.field("showExtraWindows").is_true();
    let is_shown = |row: &Object| {
        let is_wanted = shows_extra || row.field("primary").is_true() || choice_for(settings, id, row) == Some(true);
        is_wanted && !row.contains("source_window_id")
    };
    pools(provider, settings).into_iter().flat_map(|pool| pool.rows).filter(is_shown).collect()
}

/// The text of the button; empty while the settings hide it. `cards` is what the widget shows of `providers`.
pub fn button(providers: &[Object], cards: &[Object], settings: &Object) -> SharedString {
    if !settings.field("showExtraWindows").is_true() {
        return SharedString::new();
    }
    let is_on_card = |provider: &Object, pool: &str, row: &Object| {
        cards.iter().filter(|card| base_id(card) == base_id(provider)).any(|card| {
            // The card of a separate pool is named after it.
            let own = card.text("id").and_then(|id| id.split_once('~')).map(|(_, pool)| pool);
            card.field("windows").objects().any(|window| {
                window.field("id") == row.field("source_window_id")
                    && own.unwrap_or(pool_of(window)) == pool
                    && !window.field("hidden_by_default").is_true()
            })
        })
    };
    let mut more = 0;
    for provider in providers {
        for pool in pools(provider, settings) {
            let is_more = |row: &&Object| !row.field("primary").is_true() && !is_on_card(provider, &pool.id, row);
            more += pool.rows.iter().filter(is_more).count();
        }
    }
    match more {
        // Only the portrait shape has room for the number.
        _ if shape::of(settings) != WidgetShape::Portrait => "All limits".into(),
        0 => "All limits".into(),
        1 => "1 more limit".into(),
        _ => format!("{more} more limits").into(),
    }
}

/// `7 day` and `Models · 5h` are named as on the cards.
fn label(row: &Object) -> String {
    let label = row.text("label").unwrap_or_default().trim();
    if row.text("unit") != Some("%") {
        return label.into();
    }
    let (scope, name) = label.rsplit_once(" · ").map_or(("", label), |(scope, name)| (scope, name));
    let name = match name.to_lowercase().as_str() {
        "7 day" | "7 days" | "week" | "weekly" if scope.is_empty() => "Weekly",
        "7 day" | "7 days" | "week" | "weekly" => "weekly",
        "5 hour" | "5 hours" | "5h" | "session" => "5-hour",
        _ => return label.into(),
    };
    if scope.is_empty() { name.into() } else { format!("{scope} · {name}") }
}

pub fn amount(value: f64, unit: &str) -> String {
    let text = format!("{value:.2}");
    format!("{} {unit}", text.trim_end_matches('0').trim_end_matches('.'))
}

fn measurement(row: &Object, unit: &str) -> String {
    let number = |key: &str| plain_number(row.field(key));
    match (number("used"), number("limit"), number("remaining")) {
        (Some(used), Some(limit), _) => format!("{} of {} used", amount(used, unit), amount(limit, unit)),
        (_, _, Some(remaining)) => format!("{} remaining", amount(remaining, unit)),
        (Some(used), ..) => format!("{} used", amount(used, unit)),
        (_, Some(limit), _) => format!("{} limit", amount(limit, unit)),
        _ => "Usage unavailable".into(),
    }
}

fn note(text: impl Into<SharedString>, level: i32) -> Block {
    Block { kind: BlockKind::Note, text: text.into(), level, ..Block::default() }
}

fn heading(kind: BlockKind, top: f32, text: &str) -> Block {
    Block { kind, top, text: text.into(), ..Block::default() }
}

fn row_blocks(row: &Object, settings: &Object, now: Stamp) -> Vec<Block> {
    let credits = credits_of(row);
    let unit = row.text("unit").unwrap_or_default().trim();
    let number = |key: &str| plain_number(row.field(key));
    let share = match (unit, number("used"), number("limit")) {
        ("%", used, _) => used,
        (_, Some(used), Some(limit)) if limit > 0.0 => Some(used / limit * 100.0),
        _ => None,
    };
    let share = share.map(|share| share.clamp(0.0, 100.0));
    let estimate = if row.field("estimated").is_true() { "~" } else { "" };
    let reset = match time(row.field("resets_at")) {
        Some(reset) if settings.field("localResetTime").is_true() && reset.since(now) > 0.0 => model::clock(reset, now),
        None if unit == "%" => "Reset time unavailable".into(),
        None => String::new(),
        reset => model::countdown(reset, now),
    };
    let mut blocks = vec![Block {
        kind: BlockKind::Limit,
        top: 5.0,
        text: credits.map_or_else(|| label(row), |count| format!("Reset credits: {count}")).into(),
        end: share.map(|share| format!("{estimate}{}%", share.round())).unwrap_or_default().into(),
        note: reset.into(),
        used: share.unwrap_or(-1.0) as f32,
        level: level(share),
        ..Block::default()
    }];
    let mut details = Vec::new();
    match credits {
        Some(0) => {}
        Some(_) => blocks.extend(expiries(row, now).into_iter().enumerate().map(|(index, expiry)| {
            let start = if index == 0 { "Next reported expiry" } else { "Then" };
            let many = if expiry.count > 1 { format!(" · {} credits", expiry.count) } else { String::new() };
            let text = format!("{start}{many}: {} (expires in {})", model::clock(expiry.at, now), left(expiry.at, now));
            note(text, expiry.level)
        })),
        None if unit != "%" => details.push(measurement(row, unit)),
        None if share.is_none() => details.push("Usage unavailable".into()),
        None => {}
    }
    if let Some(credits) = row.field("credits").as_object() {
        details.push(measurement(credits, "credits"));
    }
    if row.field("stale").is_true() {
        let captured = time(row.field("captured_at")).map(|at| format!(" · captured {}", model::clock(at, now)));
        details.push(format!("Stale{}", captured.unwrap_or_default()));
    }
    if !details.is_empty() {
        blocks.push(note(details.join(" · "), 0));
    }
    blocks
}

/// All limits, below the names of their providers and pools.
pub fn list(providers: &[Object], settings: &Object, now: Stamp) -> Vec<Block> {
    let mut blocks = Vec::new();
    for provider in providers {
        let pools = pools(provider, settings);
        if pools.is_empty() {
            continue;
        }
        let name = crate::blocks::name(provider);
        let state = match provider.text("state") {
            None | Some("OK") => String::new(),
            Some(state) => format!(" · {}", state.replace('_', " ")),
        };
        let top = if blocks.is_empty() { 0.0 } else { 8.0 };
        blocks.push(heading(BlockKind::Title, top, &format!("{name}{state}")));
        for pool in pools {
            let scope = pool.label.to_lowercase();
            let is_named = pool.rows.iter().any(|row| {
                let label = label(row).to_lowercase();
                label != scope && !label.starts_with(&format!("{scope} · "))
            });
            if pool.id != "main" && scope != name.to_lowercase() && is_named {
                blocks.push(heading(BlockKind::Heading, 4.0, &pool.label));
            }
            blocks.extend(pool.rows.iter().flat_map(|row| {
                let is_stale = row.field("stale").is_true() || provider.field("stale").is_true();
                row_blocks(&row.clone().with("stale", is_stale), settings, now)
            }));
        }
    }
    if blocks.is_empty() {
        blocks.push(note("No limits reported", 0));
    }
    blocks
}

struct Expiry {
    at: Stamp,
    count: i64,
    /// As for a used quota: 1 is a warning, 2 is danger.
    level: i32,
}

fn whole(value: &Value) -> Option<i64> {
    plain_number(value).filter(|number| *number >= 0.0 && number.fract() == 0.0).map(|number| number as i64)
}

/// How many reset credits this limit has, if it is one.
fn credits_of(row: &Object) -> Option<i64> {
    (row.text("id") == Some(RESET_CREDITS)).then(|| whole(row.field("remaining"))).flatten()
}

/// When credits expire: the first time, and later ones that are close.
fn expiries(row: &Object, now: Stamp) -> Vec<Expiry> {
    let mut times: Vec<(Stamp, i64)> = Vec::new();
    let mut add = |value: &Value, count: i64| {
        times.extend(time(value).filter(|at| at.since(now) > 0.0).map(|at| (at, count)));
    };
    let grants: Vec<&Object> = row.field("grants").objects().collect();
    let dates = row.field("credit_expiries").as_array().unwrap_or_default();
    if !grants.is_empty() {
        for grant in grants.iter().filter(|grant| !grant.field("paused").is_true()) {
            let left = whole(grant.field("left")).unwrap_or(0);
            if left > 0 {
                add(grant.field("ends_at"), left);
            }
        }
    } else if !dates.is_empty() {
        dates.iter().for_each(|date| add(date, 1));
    } else {
        add(row.field("expires_at"), 1);
    }
    times.sort_by(|(a, _), (b, _)| a.epoch().total_cmp(&b.epoch()));
    let mut expiries: Vec<Expiry> = Vec::new();
    for (at, count) in times {
        match expiries.last_mut().filter(|last| last.at == at) {
            Some(last) => last.count += count,
            None => {
                let left = at.since(now);
                expiries.push(Expiry { at, count, level: i32::from(left < 14.0 * DAY) + i32::from(left < 7.0 * DAY) });
            }
        }
    }
    let mut index = 0;
    expiries.retain(|expiry| {
        index += 1;
        index == 1 || expiry.level > 0
    });
    expiries
}

fn left(at: Stamp, now: Stamp) -> String {
    let minutes = (at.since(now) / 60.0) as i64;
    let (days, hours, minutes) = (minutes / 1440, minutes % 1440 / 60, minutes % 60);
    match (days, hours, minutes) {
        (7.., ..) | (1.., 0, _) => format!("{days}d"),
        (1.., ..) => format!("{days}d {hours}h"),
        (_, 1.., 0) => format!("{hours}h"),
        (_, 1.., _) => format!("{hours}h {minutes}m"),
        _ => format!("{}m", minutes.max(1)),
    }
}

/// The reset credits on a card: a pill for a wide card, a line when the settings ask for it, and how soon they expire.
#[derive(Default)]
pub struct Credits {
    pub pill: String,
    pub line: String,
    pub level: i32,
}

pub fn credits(card: &Object, settings: &Object, now: Stamp) -> Credits {
    let id = card.text("id").unwrap_or_default();
    let chosen = choice(settings, &format!("{id}/reset-credits"));
    let is_fresh = |row: &&Object| credits_of(row).is_some() && !row.field("stale").is_true();
    let row = card.field("limit_meters").objects().find(is_fresh);
    let count = row.and_then(credits_of);
    let (Some(row), Some(count), None | Some(true)) = (row, count, chosen) else { return Credits::default() };
    if card.field("stale").is_true() || !card.field("base_id").is_null() {
        return Credits::default();
    }
    let expiries = if count > 0 { expiries(row, now) } else { Vec::new() };
    let texts: Vec<String> = expiries
        .iter()
        .map(|expiry| match expiry.count {
            1 => left(expiry.at, now),
            count => format!("{count}× {}", left(expiry.at, now)),
        })
        .collect();
    let start = if texts.len() == 1 { " · expires in " } else { " · " };
    let when = if texts.is_empty() { String::new() } else { format!("{start}{}", texts.join(" · ")) };
    let has_pill = settings.field("showExtraWindows").is_true() && card.text("state") == Some("OK");
    Credits {
        pill: if has_pill { format!("Reset credits: {count}") } else { String::new() },
        line: if chosen == Some(true) { format!("Reset credits {count}{when}") } else { String::new() },
        level: expiries.first().map_or(0, |expiry| expiry.level),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{shown, whole};
    use quotacore::json::parse;

    fn object(text: &str) -> Object {
        parse(text).unwrap().as_object().unwrap().clone()
    }

    fn now() -> Stamp {
        Stamp::parse("2026-10-31T18:42:00+00:00").unwrap()
    }

    #[test]
    fn the_button_counts_what_no_card_shows() {
        let sample = object(include_str!("../../src/sample-snapshot.json"));
        let label = |settings: &str| {
            let settings = object(settings);
            button(&whole(&sample, &settings, now()), &shown(&sample, &settings, now()), &settings).to_string()
        };
        assert_eq!(label("{}"), "");
        assert_eq!(label(r#"{"showExtraWindows":true}"#), "4 more limits");
        assert_eq!(label(r#"{"showExtraWindows":true,"hiddenProviders":["claude","gemini","openrouter"]}"#), "All limits");
    }

    #[test]
    fn a_pool_with_its_own_card_is_not_counted() {
        let snapshot = object(
            r#"{"generated_at":"2026-10-31T18:42:00+00:00","providers":[{"id":"gemini","state":"OK","windows":[
            {"id":"a","label":"Weekly","used_percent":1},
            {"id":"b","label":"Other · Weekly","used_percent":2,"hidden_by_default":true,"pool":{"id":"other","label":"Other"}}]}]}"#,
        );
        let label = |settings: &str| {
            let settings = object(settings);
            button(&whole(&snapshot, &settings, now()), &shown(&snapshot, &settings, now()), &settings).to_string()
        };
        assert_eq!(label(r#"{"showExtraWindows":true}"#), "1 more limit");
        assert_eq!(label(r#"{"showExtraWindows":true,"separatePools":true}"#), "All limits");
    }

    #[test]
    fn the_list_names_pools_and_explains_missing_numbers() {
        let provider = object(
            r#"{"id":"gemini","label":"Google Gemini","state":"RATE_LIMITED","windows":[
                {"id":"a","label":"5h","used_percent":80.4,"resets_at":"2026-10-31T20:42:00+00:00"},
                {"id":"b","label":"Weekly","used_percent":3,"pool":{"id":"argon","label":"Argon"},"hidden_by_default":true}],
                "meters":[{"id":"c","label":"Balance","unit":"USD","used":2.5,"limit":10}]}"#,
        );
        let blocks = list(&[provider], &object(r#"{"showExtraWindows":true}"#), now());
        let texts: Vec<_> = blocks.iter().map(|block| (block.text.as_str(), block.end.as_str(), block.note.as_str())).collect();
        assert_eq!(texts[0].0, "Google Gemini · RATE LIMITED");
        assert_eq!((texts[1], blocks[1].level), (("5-hour", "80%", "2h 0m"), 2));
        assert!(texts.contains(&("Argon", "", "")));
        assert!(texts.contains(&("Weekly", "3%", "Reset time unavailable")));
        assert!(texts.contains(&("Balance", "25%", "")) && texts.contains(&("2.5 USD of 10 USD used", "", "")));
        assert_eq!(list(&[], &Object::new(), now())[0].text, "No limits reported");
    }

    #[test]
    fn reset_credits_say_when_they_expire() {
        let card = |dates: &str| {
            object(&format!(
                r#"{{"id":"codex","state":"OK","limit_meters":[{{"id":"{RESET_CREDITS}","label":"Reset credits",
                "unit":"credits","primary":false,"remaining":3,"credit_expiries":[{dates}]}}]}}"#
            ))
        };
        let line = |dates: &str| {
            let settings = object(r#"{"showExtraWindows":true,"limitVisibility":{"codex/reset-credits":true}}"#);
            let credits = credits(&card(dates), &settings, now());
            (credits.line, credits.level)
        };
        assert_eq!(line(r#""2026-11-02T20:42:00+00:00""#), ("Reset credits 3 · expires in 2d 2h".into(), 2));
        assert_eq!(line(r#""2026-12-24T18:42:00+00:00""#), ("Reset credits 3 · expires in 54d".into(), 0));
        let two = r#""2026-11-09T18:42:00+00:00","2026-11-09T18:42:00+00:00","2026-11-12T18:42:00+00:00""#;
        assert_eq!(line(two), ("Reset credits 3 · 2× 9d · 12d".into(), 1));
        assert_eq!(line(r#""2026-10-01T00:00:00+00:00""#).0, "Reset credits 3");
        let plain = credits(&card(""), &object(r#"{"showExtraWindows":true}"#), now());
        assert_eq!((plain.pill.as_str(), plain.line.as_str()), ("Reset credits: 3", ""));
        assert_eq!(credits(&card(""), &object(r#"{"limitVisibility":{"codex/reset-credits":false}}"#), now()).pill, "");
    }
}
