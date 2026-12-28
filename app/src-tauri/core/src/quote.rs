//! Opt-in daily quotation cards from Wikiquote. No credentials, translation or built-in quotes.
use crate::http::{self, Failure};
use crate::json::{self, Object, Value};
use crate::limit_meters::quote as percent_encode;
use crate::obj;
use crate::paths::{atomic_json, data_path, open_private, read_object};
use crate::time::{Day, Stamp};
use crate::value::{is_encodable, is_writable, small_count};
use crate::wikitext::{clean, clean_field, first_link, parameter, split_work, without_comments, year_of};
use std::io;
use std::time::{Duration, Instant};

pub const MODES: [&str; 5] = ["qotd", "born", "died", "on-this-day", "mixed"];
const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const FIRST_YEAR: i64 = 2005;
const MAX_PAGES: i64 = 22;
const ROUND: Duration = Duration::from_secs(40);
/// Kept free for the author lookups, which run after the pages.
const LOOKUP_RESERVE: Duration = Duration::from_secs(8);
const USER_AGENT: &str = "AI-Usage/0.1 (https://github.com/Berkayr/AI-Usage)";

/// Why an author lookup failed; the text is stored, so it never contains a server response.
type Problem = &'static str;
const INVALID: Problem = "invalid Wikidata response";

fn request(host: &str, parameters: &[(&str, &str)], deadline: Instant) -> Result<Value, Problem> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err("time limit reached");
    }
    let encode = |text: &str| percent_encode(text).replace("%20", "+");
    let query: Vec<String> = parameters.iter().map(|(key, value)| format!("{key}={}", encode(value))).collect();
    let options = http::Options {
        headers: &[("User-Agent", USER_AGENT), ("Accept", "application/json")],
        timeout: left.min(Duration::from_secs(8)),
        proxy: true,
    };
    let body =
        http::get(&format!("https://{host}/w/api.php?{}", query.join("&")), &options).map_err(|failure| match failure {
            Failure::TooLarge => "response exceeds 1 MiB limit",
            Failure::Status { .. } | Failure::Unavailable => "network error",
        })?;
    json::parse_bytes(&body).ok().filter(|value| value.as_object().is_some()).ok_or(INVALID)
}

struct Today {
    day: Day,
    month: &'static str,
    number: String,
}

impl Today {
    fn new(day: Day) -> Self {
        let (_, month, number) = day.civil();
        Self { day, month: MONTHS[month as usize - 1], number: number.to_string() }
    }
}

fn daily_card(page: &str, title: &str, today: &Today) -> Option<Object> {
    let page = without_comments(page);
    let text = clean(parameter(&page, "quote"));
    if text.is_empty() {
        return None;
    }
    let author = parameter(&page, "author");
    let (name, work) = split_work(author);
    // A link that starts after "in" names the work.
    let author_page = match first_link(author).filter(|_| first_link(name).is_some()) {
        Some(link) => link.split('#').next().unwrap_or_default().replace('_', " ").trim().to_owned(),
        None => clean(name),
    };
    let source = ["source", "context"].map(|key| parameter(&page, key)).into_iter().find(|text| !text.is_empty());
    let context = clean(&["source", "comment", "context"].map(|key| parameter(&page, key)).join(" "));
    let name = clean_field(name);
    let day = title.rsplit('/').next().unwrap_or_default();
    Some(obj! {
        "quote" => text, "author" => if name.is_empty() { "Unknown" } else { &name },
        "work" => clean_field(work.or(source).unwrap_or_default()), "author_description" => "",
        "author_page" => author_page, "reason" => format!("Wikiquote's pick for {day}"),
        "source_url" => format!("https://en.wikiquote.org/wiki/{}", percent_encode(&title.replace(' ', "_"))),
        "license" => "CC BY-SA 4.0", "kind" => "qotd", "said_year" => year_of(&context, today.month, &today.number),
    })
}

fn statement(claim: &Value) -> &Value {
    claim.field("mainsnak").field("datavalue").field("value")
}

/// "Born on this day, 1815" when the single undisputed date matches today.
fn anniversary(entity: &Value, property: &str, today: Day, verb: &str) -> Option<String> {
    let claims = entity.field("claims").field(property).as_array()?;
    let rank = |claim: &&Value| claim.text("rank").unwrap_or_default().to_owned();
    let usable: Vec<&Value> = claims.iter().filter(|claim| claim.as_object().is_some() && rank(claim) != "deprecated").collect();
    let preferred: Vec<&Value> = usable.iter().copied().filter(|claim| rank(claim) == "preferred").collect();
    let usable = if preferred.is_empty() { usable } else { preferred };
    let is_gregorian =
        |text: &str| text.trim_start_matches("https").trim_start_matches("http") == "://www.wikidata.org/entity/Q1985727";
    let dates = usable.into_iter().map(statement).filter_map(|value| {
        let is_exact = small_count(value.field("precision")).is_some_and(|precision| precision >= 11);
        value.text("time").filter(|_| is_exact && value.text("calendarmodel").is_some_and(is_gregorian))
    });
    let mut dates: Vec<&str> = dates.collect();
    dates.dedup();
    let [date] = dates.as_slice() else { return None };
    let (year, rest) = date.strip_prefix('+')?.split_once('-')?;
    let (_, month, day) = today.civil();
    let is_today = rest.starts_with(&format!("{month:02}-{day:02}T")) && year.bytes().all(|b| b.is_ascii_digit());
    let year = Some(year.trim_start_matches('0')).filter(|year| !year.is_empty()).unwrap_or("0");
    is_today.then(|| format!("{verb} on this day, {year}"))
}

fn find_author(title: &str, deadline: Instant) -> Result<Option<Value>, Problem> {
    let parameters = [
        ("action", "wbgetentities"),
        ("sites", "enwikiquote"),
        ("titles", title),
        ("props", "claims|sitelinks|descriptions"),
        ("languages", "en"),
        ("format", "json"),
    ];
    let data = request("www.wikidata.org", &parameters, deadline)?;
    if !data.field("error").is_null() {
        return Err("Wikidata API error");
    }
    let is_author = |entity: &&Value| {
        let is_human = |claim: &Value| statement(claim).text("id") == Some("Q5");
        let kinds = entity.field("claims").field("P31").as_array();
        entity.field("sitelinks").field("enwikiquote").text("title") == Some(title)
            && kinds.is_some_and(|claims| claims.iter().any(is_human))
    };
    let entities = data.field("entities").as_object().ok_or(INVALID)?;
    Ok(entities.values().filter(is_author).last().cloned())
}

fn add_author(card: &mut Object, authors: &[(String, Result<Option<Value>, Problem>)], today: Day) {
    let page = card.remove("author_page").unwrap_or_default();
    let found = authors.iter().find(|(title, _)| Some(title.as_str()) == page.as_str());
    let entity = found.and_then(|(_, found)| found.as_ref().ok()?.as_ref()).unwrap_or(&json::NULL);
    let lookup = match found {
        None => "no author identity".to_owned(),
        Some((_, Ok(_))) => "ok".into(),
        Some((_, Err(problem))) => format!("failed: {problem}"),
    };
    let description = entity.field("descriptions").field("en").text("value").map(clean);
    card.set("author_description", description.unwrap_or_default());
    if lookup.starts_with("failed:") {
        card.set("anniversary_lookup", lookup);
        card.set("diagnostic", "Anniversary lookup failed (see anniversary_lookup)");
    } else {
        card.set("anniversary_lookup", lookup);
    }
    let kinds = [("born", "P569", "Born"), ("died", "P570", "Died")];
    let reasons =
        kinds.into_iter().filter_map(|(kind, id, verb)| Some((kind.to_owned(), anniversary(entity, id, today, verb)?.into())));
    card.set("anniversaries", reasons.collect::<Object>());
}

/// Today's quotation of every year, within one shared time limit.
fn fetch(today: Day) -> Option<Vec<Object>> {
    let deadline = Instant::now() + ROUND;
    let names = Today::new(today);
    let year = today.civil().0;
    let mut cards: Vec<Object> = Vec::new();
    for year in (FIRST_YEAR.max(year - MAX_PAGES + 1)..=year).rev() {
        let title = format!("Wikiquote:Quote of the day/{} {}, {year}", names.month, names.number);
        let parameters = [
            ("action", "parse"),
            ("prop", "wikitext"),
            ("page", title.as_str()),
            ("format", "json"),
            ("formatversion", "2"),
            ("maxlag", "5"),
        ];
        // A missing historical page must not discard the other years.
        let Ok(data) = request("en.wikiquote.org", &parameters, deadline - LOOKUP_RESERVE) else { continue };
        let card = data.field("parse").text("wikitext").and_then(|page| daily_card(page, &title, &names));
        cards.extend(card.filter(|card| cards.iter().all(|other| other.field("quote") != card.field("quote"))));
    }
    let mut authors: Vec<(String, Result<Option<Value>, Problem>)> = Vec::new();
    for title in cards.iter().filter_map(|card| card.text("author_page")).filter(|title| !title.is_empty()) {
        if authors.iter().all(|(known, _)| known != title) {
            authors.push((title.to_owned(), find_author(title, deadline)));
        }
    }
    cards.iter_mut().for_each(|card| add_author(card, &authors, names.day));
    (!cards.is_empty()).then_some(cards)
}

fn matching(cards: &[Object], kind: &str) -> Vec<Object> {
    let reason = |card: &Object| match kind {
        "on-this-day" => card.text("said_year").filter(|year| !year.is_empty()).map(|year| format!("Said on this day, {year}")),
        _ => card.field("anniversaries").text(kind).filter(|reason| !reason.is_empty()).map(str::to_owned),
    };
    cards.iter().filter_map(|card| Some(card.clone().with("kind", kind).with("reason", reason(card)?))).collect()
}

fn with_notice(cards: &[Object], message: &str) -> Vec<Object> {
    let notice = |card: &Object| match card.text("diagnostic").filter(|text| !text.is_empty()) {
        Some(earlier) => format!("{earlier}; {message}"),
        None => message.to_owned(),
    };
    cards.iter().map(|card| card.clone().with("diagnostic", notice(card))).collect()
}

fn author(card: &Object) -> String {
    card.text("author").unwrap_or_default().replace('_', " ").trim().to_lowercase()
}

/// Up to four different quotations, repeating an author only when the pool is too small.
fn distinct(cards: &[Object]) -> Vec<Object> {
    let mut chosen: Vec<Object> = Vec::new();
    for limit in [1, 2] {
        for card in cards {
            let by_author = chosen.iter().filter(|other| author(other) == author(card)).count();
            let is_known = chosen.iter().any(|other| other.field("quote") == card.field("quote"));
            if !is_known && by_author < limit && chosen.len() < 4 {
                chosen.push(card.clone());
            }
        }
    }
    chosen
}

/// The longest choice of one card per group, with different authors and quotations.
fn one_per_group<'a>(groups: &[&'a [Object]], chosen: &[&'a Object]) -> Vec<&'a Object> {
    let Some((group, rest)) = groups.split_first() else { return chosen.to_vec() };
    let mut best = chosen.to_vec();
    for card in *group {
        if chosen.iter().any(|other| author(other) == author(card) || other.field("quote") == card.field("quote")) {
            continue;
        }
        let result = one_per_group(rest, &[chosen, &[card]].concat());
        if result.len() > best.len() {
            best = result;
        }
        if best.len() == chosen.len() + groups.len() {
            return best;
        }
    }
    let skipped = one_per_group(rest, chosen);
    if skipped.len() > best.len() { skipped } else { best }
}

fn mixed(groups: &[&[Object]]) -> Vec<Object> {
    let groups: Vec<&[Object]> = groups.iter().copied().filter(|group| !group.is_empty()).collect();
    let chosen = one_per_group(&groups, &[]).into_iter().cloned();
    distinct(&chosen.chain(groups.iter().flat_map(|group| group.iter().cloned())).collect::<Vec<_>>())
}

fn lookup_status(cards: &[Object]) -> String {
    let mut failures: Vec<&str> = Vec::new();
    for lookup in cards.iter().filter_map(|card| card.text("anniversary_lookup")).filter(|text| text.starts_with("failed:")) {
        if !failures.contains(&lookup) {
            failures.push(lookup);
        }
    }
    if failures.is_empty() { "ok".into() } else { failures.join("; ") }
}

fn select(cards: &[Object], mode: &str) -> Vec<Object> {
    let first = &cards[..cards.len().min(1)];
    let has_failed = lookup_status(cards).starts_with("failed:");
    let [said, born, died] = ["on-this-day", "born", "died"].map(|kind| matching(cards, kind));
    match mode {
        "qotd" => {
            let reason = |card: &Object| {
                let days = card.field("anniversaries");
                let known = [days.field("died"), days.field("born"), card.field("reason")];
                known.into_iter().find(|reason| crate::value::truthy(reason)).cloned().unwrap_or_else(|| "".into())
            };
            first.iter().map(|card| card.clone().with("reason", reason(card))).collect()
        }
        "born" | "died" => {
            let matches = if mode == "born" { born } else { died };
            if !matches.is_empty() {
                return distinct(&matches);
            }
            let missing = format!("No {mode} matches today in the daily pool; falling back to QOTD");
            distinct(&with_notice(first, if has_failed { "Anniversary lookup failed; falling back to QOTD" } else { &missing }))
        }
        "mixed" => mixed(&[&said, &died, &born, cards]),
        _ if !said.is_empty() => distinct(&said),
        _ if !born.is_empty() || !died.is_empty() => distinct(&with_notice(
            &[died, born].concat(),
            "No source date matches today in the daily pool; falling back to birth/death anniversaries",
        )),
        _ if has_failed => with_notice(first, "No source date matches today; anniversary lookup failed; falling back to QOTD"),
        _ => with_notice(first, "No source date or birth/death matches today in the daily pool; falling back to QOTD"),
    }
}

fn writable_fields(object: &Object) -> Object {
    let fields = object.iter().filter(|(key, value)| is_encodable(key) && is_writable(value));
    fields.map(|(key, value)| (key.to_owned(), value.clone())).collect()
}

fn stored_card(card: &Object) -> Option<Object> {
    let mut card = card.clone();
    if let Some(text) = card.text("quote").map(clean) {
        card.set("quote", text);
    }
    let mut stored = writable_fields(&card);
    let required = ["quote", "author", "reason", "source_url", "license"];
    if required.iter().any(|key| stored.text(key).is_none()) {
        return None;
    }
    if let Some(days) = stored.remove("anniversaries").or_else(|| card.get("anniversaries").cloned()) {
        let days = days.as_object().map(writable_fields).unwrap_or_default();
        let days = days.iter().filter(|(_, reason)| reason.as_str().is_some());
        stored.set("anniversaries", days.map(|(kind, reason)| (kind.to_owned(), reason.clone())).collect::<Object>());
    }
    for key in ["anniversary_lookup", "diagnostic"] {
        if stored.text(key).is_none() {
            stored.remove(key);
        }
    }
    // Older versions stored notices inside the reason.
    let reason = stored.text("reason").unwrap_or_default().to_owned();
    let known = ["Born on this day, ", "Died on this day, ", "Said on this day, ", "Wikiquote's pick for "];
    let (reasons, notices): (Vec<&str>, Vec<&str>) =
        reason.split("; ").partition(|part| known.iter().any(|prefix| part.starts_with(prefix)));
    if let Some(reason) = reasons.last() {
        stored.set("reason", *reason);
        let earlier = stored.text("diagnostic").unwrap_or_default().to_owned();
        let notices: Vec<&str> = [earlier.as_str()].into_iter().chain(notices).filter(|text| !text.is_empty()).collect();
        if !notices.is_empty() {
            stored.set("diagnostic", notices.join("; "));
        }
    }
    Some(stored)
}

fn read_cache() -> Object {
    let cache = read_object(&data_path("quote-cache.json")).unwrap_or_default();
    if cache.field("cards").as_array().is_none() {
        return Object::new();
    }
    let cards: Vec<Object> = cache.field("cards").objects().filter_map(stored_card).collect();
    let mut stored = writable_fields(&cache);
    stored.remove("cards");
    stored.with("cards", cards)
}

/// Today's cards; contacts Wikiquote at most once a day, even when that attempt fails.
pub fn daily_quote(mode: &str) -> io::Result<Object> {
    let path = data_path("quote.lock");
    std::fs::create_dir_all(crate::paths::home_dir())?;
    let lock = open_private(&path)?;
    lock.lock()?;
    let today = Stamp::now().local().unwrap_or_else(Stamp::now).day();
    let path = data_path("quote-cache.json");
    let mut cache = read_cache();
    if cache.text("attempt_date") != Some(&today.iso()) {
        if !cache.contains("cards") {
            cache.set("cards", Vec::<Value>::new());
        }
        cache.set("attempt_date", today.iso());
        cache.set("status", "offline");
        atomic_json(&path, &cache.clone().into())?;
        if let Some(cards) = fetch(today) {
            cache.set("cards", cards);
            cache.set("date", today.iso());
            cache.set("status", "ok");
        }
        atomic_json(&path, &cache.clone().into())?;
    }
    let cards: Vec<Object> = cache.field("cards").objects().cloned().collect();
    let status = cache.get("status").cloned().unwrap_or_else(|| "offline".into());
    Ok(obj! {
        "status" => status, "date" => cache.field("date"), "anniversary_lookup" => lookup_status(&cards),
        "cards" => select(&cards, mode),
    })
}
