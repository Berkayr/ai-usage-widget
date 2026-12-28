//! Which providers and quotas are shown, in which order and under which name.
//! Follows `live-startup.js`, `provider-layout.js`, `limits.js` and `display-privacy.js`.

use quotacore::json::{Object, Value};
use quotacore::time::Stamp;
use quotacore::value::{nonblank, plain_number};

use crate::model::NAMES;
use crate::{WidgetShape, shape};

/// Older data is marked as stale, also when nothing refreshes it any more.
const MAX_AGE: f64 = 600.0;

/// The cards, with the quotas that the settings let them show.
pub fn shown(snapshot: &Object, settings: &Object, now: Stamp) -> Vec<Object> {
    let mut cards = known(snapshot, settings, now).into_iter().flat_map(|provider| split(provider, settings)).collect();
    arrange(&mut cards, settings);
    cards
}

/// The providers behind the cards, with all their quotas.
pub fn whole(snapshot: &Object, settings: &Object, now: Stamp) -> Vec<Object> {
    let mut providers = known(snapshot, settings, now);
    arrange(&mut providers, settings);
    providers
}

fn known(snapshot: &Object, settings: &Object, now: Stamp) -> Vec<Object> {
    let generated = snapshot.text("generated_at").and_then(Stamp::parse);
    let is_old = generated.is_none_or(|at| now.since(at).abs() > MAX_AGE);
    let known = snapshot.field("providers").objects().filter(|provider| {
        nonblank(provider.field("id")).is_some()
            && !matches!(provider.text("state"), None | Some("DISABLED"))
            && provider.field("enabled") != &Value::Bool(false)
    });
    let mut providers: Vec<Object> = known.cloned().collect();
    if settings.field("privacy").field("hide_account").is_true() {
        providers = providers.into_iter().enumerate().map(|(index, provider)| anonymous(provider, index)).collect();
    }
    for provider in &mut providers {
        let captured = provider.either(&["captured_at", "last_success_at"]).as_str().and_then(Stamp::parse);
        if is_old || captured.is_some_and(|at| at.since(now) > MAX_AGE) {
            provider.set("stale", true);
        }
    }
    if providers.iter().any(has_data) {
        providers.retain(|provider| provider.text("state") != Some("NOT_INSTALLED"));
    }
    providers
}

/// The provider that names, colors and orders a card; a separate pool belongs to its provider.
pub fn base_id(card: &Object) -> &str {
    card.text("base_id").or(card.text("id")).unwrap_or_default()
}

fn has_data(provider: &Object) -> bool {
    let is_installed = provider.text("state") != Some("NOT_INSTALLED");
    let has_number = |rows: &str, keys: &[&str]| {
        provider.field(rows).objects().any(|row| keys.iter().any(|key| plain_number(row.field(key)).is_some()))
    };
    is_installed && (has_number("windows", &["used_percent"]) || has_number("meters", &["remaining", "used", "limit"]))
}

pub fn pool_of(window: &Object) -> &str {
    nonblank(window.field("pool").field("id")).map_or("main", str::trim)
}

/// Leaves out hidden quotas, and gives other pools their own cards when the settings ask for it.
fn split(provider: Object, settings: &Object) -> Vec<Object> {
    let id = provider.text("id").unwrap_or_default().to_owned();
    let is_separate = settings.field("separatePools").is_true();
    // Without separate cards, extra windows are only in the list of all limits.
    let shows_extra = is_separate && settings.field("showExtraWindows").is_true();
    let windows: Vec<Object> = provider.field("windows").objects().cloned().collect();
    let is_extra = |window: &Object| window.field("hidden_by_default").is_true();
    let has_value = |window: &Object| plain_number(window.field("used_percent")).is_some();
    let choice = |pool: &str| match settings.field("limitVisibility").field(&format!("{id}/{pool}")) {
        Value::Bool(choice) => Some(*choice),
        _ => None,
    };
    let is_shown = |window: &Object| match pool_of(window) {
        "main" => choice("main").unwrap_or(true) && (!is_extra(window) || (shows_extra && has_value(window))),
        pool => {
            let by_default = || windows.iter().any(|other| pool_of(other) == pool && !is_extra(other));
            has_value(window) && choice(pool).unwrap_or_else(|| shows_extra || by_default())
        }
    };
    // A pool that is shown is not extra any more.
    let as_shown = |window: &Object| match pool_of(window) {
        "main" => window.clone(),
        _ => window.clone().with("hidden_by_default", false),
    };
    let visible: Vec<Object> = windows.iter().filter(|window| is_shown(window)).map(as_shown).collect();
    if !is_separate {
        return vec![provider.with("windows", visible)];
    }
    let mut pools: Vec<&str> = visible.iter().map(pool_of).filter(|pool| *pool != "main").collect();
    pools.sort_unstable();
    pools.dedup();
    let card = |pool: &str| {
        let label = visible
            .iter()
            .find(|window| pool_of(window) == pool)
            .and_then(|window| nonblank(window.field("pool").field("label")));
        let label = label.unwrap_or(pool).to_owned();
        let prefix = format!("{label} · ");
        let windows = visible.iter().filter(|window| pool_of(window) == pool).map(|window| {
            let name = window.text("label").unwrap_or_default();
            let name = name.strip_prefix(prefix.as_str()).unwrap_or(name).to_owned();
            window.clone().with("label", name).with("pool", Value::Null)
        });
        let card = provider.clone().with("id", format!("{id}~{pool}")).with("base_id", id.clone());
        let card = card.with("label", label).with("windows", windows.collect::<Vec<_>>()).with("meters", Value::Null);
        // The history belongs to the provider; a copy per card would be counted twice.
        card.with("history", Value::Null).with("quota_history", Value::Null)
    };
    let others: Vec<Object> = pools.iter().map(|pool| card(pool)).collect();
    let main: Vec<Object> = visible.iter().filter(|window| pool_of(window) == "main").cloned().collect();
    let mut cards = Vec::new();
    if choice("main") != Some(false) || others.is_empty() {
        cards.push(provider.clone().with("windows", main));
    }
    cards.extend(others);
    cards
}

fn arrange(cards: &mut Vec<Object>, settings: &Object) {
    let list = |key: &str| settings.field(key).as_array().unwrap_or_default();
    let place = |id: &str, key: &str| list(key).iter().position(|entry| entry.as_str() == Some(id));
    let either = |card: &Object, key: &str| place(card.text("id").unwrap_or_default(), key).or_else(|| place(base_id(card), key));
    cards.retain(|card| either(card, "hiddenProviders").is_none());
    cards.sort_by_key(|card| either(card, "providerOrder").unwrap_or(usize::MAX));
    // An odd number of cards leaves room for one that stands out.
    let is_first = settings.text("featuredPosition") == Some("top");
    if shape::of(settings) == WidgetShape::Square {
        // It moves within its page.
        for page in cards.chunks_mut(shape::PAGE) {
            match featured(page, settings) {
                Some(index) if is_first => page[..=index].rotate_right(1),
                Some(index) => page[index..].rotate_left(1),
                None => {}
            }
        }
    }
    if cards.len().is_multiple_of(2) || shape::of(settings) != WidgetShape::Portrait {
        return;
    }
    let index = match settings.text("featuredProvider") {
        None => Some(cards.len() - 1),
        Some(_) => featured(cards, settings),
    };
    if let Some(index) = index {
        let card = cards.remove(index);
        cards.insert(if is_first { 0 } else { cards.len() }, card);
    }
}

/// The card that stands out: a chosen one, or the one with the highest usage.
pub fn featured(cards: &[Object], settings: &Object) -> Option<usize> {
    let usage = |card: &Object| {
        let used = card.field("windows").objects().filter_map(|window| plain_number(window.field("used_percent")));
        used.fold(-1.0, f64::max)
    };
    match settings.text("featuredProvider") {
        Some("none") => None,
        Some("first") => (!cards.is_empty()).then_some(0),
        // The first of the highest.
        None | Some("auto") => (0..cards.len()).rev().max_by(|a, b| usage(&cards[*a]).total_cmp(&usage(&cards[*b]))),
        Some(id) => {
            let own = cards.iter().position(|card| card.text("id") == Some(id));
            own.or_else(|| cards.iter().position(|card| base_id(card) == id))
        }
    }
}

/// All providers, without what could name the account when the settings hide it.
pub fn unnamed(snapshot: &Object, settings: &Object) -> Vec<Object> {
    let hides_account = settings.field("privacy").field("hide_account").is_true();
    let all = snapshot.field("providers").objects().cloned().enumerate();
    all.map(|(index, provider)| if hides_account { anonymous(provider, index) } else { provider }).collect()
}

/// Without anything that could name the account, for screenshots and shared screens.
fn anonymous(provider: Object, index: usize) -> Object {
    let account = format!("Account {}", index + 1);
    let rows = |key: &str| -> Vec<Object> {
        let rows = provider.field(key).objects().enumerate().map(|(row_index, row)| {
            let label = row.text("label").filter(|label| ["5-hour", "Weekly"].contains(label));
            let label = label.map_or_else(|| format!("Quota {}", row_index + 1), str::to_owned);
            let row = row.clone().with("label", label);
            match row.field("pool").as_object().cloned() {
                Some(pool) => row.with("pool", pool.with("label", account.as_str())),
                None => row,
            }
        });
        rows.collect()
    };
    let (windows, meters, limits) = (rows("windows"), rows("meters"), rows("limit_meters"));
    let mut provider = provider.with("windows", windows).with("meters", meters).with("limit_meters", limits);
    for key in ["account", "plan", "error", "message", "detail"] {
        provider.set(key, Value::Null);
    }
    let known = NAMES.iter().find(|(id, ..)| provider.text("id") == Some(id)).map(|(_, name, _)| (*name).to_owned());
    provider.with("label", known.unwrap_or(account))
}

#[cfg(test)]
mod tests {
    use super::*;
    use quotacore::json::parse;

    const NOW: &str = "2026-10-31T18:42:00+00:00";

    fn object(text: &str) -> Object {
        parse(text).unwrap().as_object().unwrap().clone()
    }

    fn ids(settings: &str) -> Vec<String> {
        let snapshot = object(include_str!("../../src/sample-snapshot.json"));
        let cards = shown(&snapshot, &object(settings), Stamp::parse(NOW).unwrap());
        cards.iter().map(|card| card.text("id").unwrap().to_owned()).collect()
    }

    #[test]
    fn settings_choose_and_order_the_cards() {
        let hidden = r#""hiddenProviders":["openrouter","deepseek","jetbrains"]"#;
        // Copilot is not installed, which only matters while nothing else has data.
        assert_eq!(ids(&format!("{{{hidden}}}")), ["claude", "codex", "gemini"]);
        assert_eq!(ids(&format!(r#"{{{hidden},"providerOrder":["gemini"]}}"#)), ["gemini", "claude", "codex"]);
        let featured = format!(r#"{{{hidden},"featuredProvider":"auto","featuredPosition":"top"}}"#);
        assert_eq!(ids(&featured), ["codex", "claude", "gemini"]);
    }

    #[test]
    fn a_pool_can_be_shown_hidden_or_get_its_own_card() {
        let snapshot = object(
            r#"{"generated_at":"2026-10-31T18:42:00+00:00","providers":[{"id":"gemini","state":"OK","windows":[
            {"id":"a","label":"Weekly","used_percent":1},
            {"id":"b","label":"Other · Weekly","used_percent":2,"hidden_by_default":true,"pool":{"id":"other","label":"Other"}}]}]}"#,
        );
        let cards = |settings: &str| shown(&snapshot, &object(settings), Stamp::parse(NOW).unwrap());
        let count = |settings: &str| cards(settings)[0].field("windows").objects().count();
        assert_eq!((count("{}"), count(r#"{"showExtraWindows":true}"#)), (1, 1));
        assert_eq!(count(r#"{"limitVisibility":{"gemini/other":true}}"#), 2);
        let separate = cards(r#"{"separatePools":true,"showExtraWindows":true}"#);
        assert_eq!((separate.len(), base_id(&separate[1])), (2, "gemini"));
        let window = separate[1].field("windows").objects().next().unwrap().clone();
        assert_eq!((separate[1].text("label"), window.text("label")), (Some("Other"), Some("Weekly")));
    }

    #[test]
    fn old_data_is_stale_and_private_data_is_left_out() {
        let snapshot = object(
            r#"{"generated_at":"2026-10-31T18:42:00+00:00","providers":[
            {"id":"claude","state":"OK","plan":"Pro","account":"a@example.com","windows":[{"label":"a@example.com","used_percent":1}]},
            {"id":"own","label":"a@example.com","state":"OK"}]}"#,
        );
        let private = object(r#"{"privacy":{"hide_account":true}}"#);
        let cards = shown(&snapshot, &private, Stamp::parse("2026-10-31T18:53:00+00:00").unwrap());
        assert!(cards.iter().all(|card| card.field("stale").is_true()));
        assert!(!quotacore::json::line(&Value::from(cards)).contains("example.com"));
        let fresh = shown(&snapshot, &private, Stamp::parse(NOW).unwrap());
        assert!(fresh[0].field("stale").is_null());
    }

    #[test]
    fn names_of_private_accounts_are_left_out_of_the_settings_too() {
        let private = object(r#"{"privacy":{"hide_account":true}}"#);
        // A known provider can also carry the name of the account.
        let snapshot = object(r#"{"providers":[{"id":"claude","label":"a@example.com","state":"OK"},{"label":"no ID"}]}"#);
        assert_eq!(unnamed(&snapshot, &private)[0].text("label"), Some("Claude"));
        assert_eq!(unnamed(&snapshot, &Object::new())[0].text("label"), Some("a@example.com"));
        for (section, control) in [(3, "Claude"), (5, "Tray provider")] {
            let fields = |settings: &Object| crate::settings::fields(section, &snapshot, settings, &[]);
            let shows_account = |settings: &Object| {
                fields(settings).iter().any(|field| {
                    let options = match &field.control {
                        crate::settings::Control::Choice { current, options } => {
                            options.iter().map(|(name, _)| name.as_str()).chain([current.as_str()]).collect()
                        }
                        _ => Vec::new(),
                    };
                    options.into_iter().chain([field.label.as_str()]).any(|text| text.contains("example.com"))
                })
            };
            let chosen = private.clone().with("tray", object(r#"{"provider":"claude"}"#));
            assert!(shows_account(&Object::new()) && !shows_account(&chosen));
            assert!(fields(&chosen).iter().any(|field| field.label == control));
        }
    }
}
