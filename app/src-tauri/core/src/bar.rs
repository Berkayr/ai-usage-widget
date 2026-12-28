//! One-line output for desktop panels, read from the shared snapshot; never contacts providers.
use crate::display_privacy::private_snapshot;
use crate::json::{self, LONE_SURROGATE, Object, Value};
use crate::limit_meters::read_limit_meters;
use crate::obj;
use crate::paths::{data_path, desktop_settings, read_object, setting_enabled};
use crate::samples::date;
use crate::schema::timestamp;
use crate::time::Stamp;
use crate::value::{first_truthy, general, number, plain_number, single_line, strip, text, truthy};

pub const RESET_DUE: &str = "Reset due";

/// Two-letter names of the common providers.
pub fn short_name(provider: &str) -> Option<&'static str> {
    Some(match provider {
        "claude" => "CL",
        "codex" => "CX",
        "gemini" => "GM",
        "copilot" => "CP",
        _ => return None,
    })
}

pub fn day_duration(minutes: i64) -> String {
    format!("{}d{:02}h", minutes / 1440, minutes % 1440 / 60)
}

pub fn quota_percent(used: Option<f64>, estimated: bool) -> String {
    used.map_or_else(|| "?".into(), |used| format!("{}{used:.0}%", if estimated { "~" } else { "" }))
}

/// Time until a reset, `?` when unknown.
pub fn remaining(value: &Value, now: Stamp) -> String {
    let Some(reset) = date(value) else { return "?".into() };
    let seconds = reset.since(now);
    if seconds <= 0.0 {
        return RESET_DUE.into();
    }
    let minutes = seconds as i64 / 60;
    if minutes >= 1440 { day_duration(minutes) } else { format!("{}h{:02}", minutes / 60, minutes % 60) }
}

/// The key a user's visibility choice is stored under.
pub fn pool_key(provider: &str, row: &Object) -> String {
    let name = strip(row.field("pool").text("id").unwrap_or_default());
    format!("{provider}/{}", if name.is_empty() { "main" } else { name })
}

pub fn is_hidden(visibility: &Value, key: &str) -> bool {
    matches!(visibility.field(key), Value::Bool(false))
}

fn is_extra(window: &Object) -> bool {
    truthy(window.field("hidden_by_default"))
}

pub fn amount(row: &Object, unit: &str) -> String {
    let [used, limit, left] = ["used", "limit", "remaining"].map(|key| number(row.field(key)).map(general));
    match (used, limit, left) {
        (Some(used), Some(limit), _) => format!("{used} {unit} of {limit} {unit} used"),
        (_, _, Some(left)) => format!("{left} {unit} remaining"),
        (Some(used), _, _) => format!("{used} {unit} used"),
        (_, Some(limit), _) => format!("{limit} {unit} limit"),
        _ => "Usage unavailable".into(),
    }
}

fn limit_line(provider: &Object, key: &str, row: &Object, now: Stamp, stale: bool) -> String {
    let unit = single_line(row.field("unit"));
    let reset = remaining(row.field("resets_at"), now);
    let is_due = reset == RESET_DUE;
    let mut values = Vec::new();
    values.push(match number(row.field("used")) {
        Some(used) if unit == "%" => {
            if is_due {
                quota_percent(Some(0.0), true)
            } else {
                quota_percent(Some(used), truthy(row.field("estimated")))
            }
        }
        None if unit == "%" => "Usage unavailable".into(),
        _ => amount(row, &unit),
    });
    if let Value::Object(credits) = row.field("credits") {
        values.push(amount(credits, "credits"));
    }
    if is_due {
        values.push(reset);
    } else if reset != "?" {
        values.push(format!("Resets in {reset}"));
    } else if unit == "%" {
        values.push("Reset time unavailable".into());
    }
    if let Some(expiry) = timestamp(row.field("expires_at")).filter(|text| Stamp::parse(text).is_some_and(|e| e > now)) {
        values.push(format!("Next reported expiry {expiry}"));
    }
    if is_due || row.get("stale").map_or(stale, truthy) {
        let captured = first_truthy([row.field("captured_at")]).unwrap_or(provider.field("captured_at"));
        values.push(timestamp(captured).map_or("stale".into(), |captured| format!("stale · captured {captured}")));
    }
    let pool = row.field("pool");
    let is_main = pool.as_object().is_none() || pool_key(key, row) == format!("{key}/main");
    let prefix = if is_main { String::new() } else { single_line(pool.field("label")) };
    let mut label = single_line(row.field("label"));
    if !prefix.is_empty() && !label.starts_with(&format!("{prefix} · ")) {
        label = format!("{prefix} · {label}");
    }
    format!("{label}: {}", values.join(" · "))
}

pub fn snapshot_is_old(snapshot: &Object, now: Stamp) -> bool {
    let generated = snapshot.text("generated_at").filter(|text| Stamp::has_offset(text)).and_then(Stamp::parse);
    generated.is_some_and(|generated| now.since(generated) > 600.0)
}

fn is_measured(state: &str) -> bool {
    matches!(state, "OK" | "STALE")
}
fn is_absent(state: &str) -> bool {
    matches!(state, "DISABLED" | "NOT_INSTALLED" | "NO_SUBSCRIPTION")
}
fn one_line(value: Option<&Value>, fallback: &str) -> String {
    value.map_or_else(|| fallback.to_owned(), text).replace('\n', " ")
}
fn raw_text(value: &Value) -> Value {
    value.as_str().into()
}

/// Usage between 0 and 100 that keeps the stored number's form.
fn clamp(value: &Value) -> Value {
    match plain_number(value) {
        Some(used) if used <= 0.0 => 0.into(),
        Some(used) if used >= 100.0 => 100.into(),
        _ => value.clone(),
    }
}

fn window_entry(window: &Object, now: Stamp) -> Object {
    let mut reset = remaining(window.field("resets_at"), now);
    let mut used = clamp(window.field("used_percent"));
    let mut estimated = truthy(window.field("estimated"));
    let is_due = reset == RESET_DUE;
    if is_due {
        (used, estimated) = (0.into(), true);
    }
    let percent = quota_percent(plain_number(&used), estimated);
    if is_due {
        reset += " · stale";
    }
    let label = one_line(first_truthy([window.field("label"), window.field("id")]), "Quota");
    let line = format!("{label}: {percent} · {reset}");
    obj! {
        "label" => label, "used_percent" => used, "remaining" => reset, "text" => line,
        "kind" => raw_text(window.field("kind")), "hidden" => is_extra(window), "estimated" => estimated,
    }
}

fn percent_of(entry: &Object) -> Option<f64> {
    plain_number(entry.field("used_percent"))
}

fn highest<'a>(entries: impl Iterator<Item = &'a Object>) -> Value {
    let best = entries.reduce(|best, entry| if percent_of(entry) > percent_of(best) { entry } else { best });
    best.map_or(Value::Null, |entry| entry.field("used_percent").clone())
}

pub struct Request<'a> {
    pub providers: Option<Vec<String>>,
    /// `session`, `weekly` or `both`.
    pub window: &'a str,
    pub visibility: &'a Value,
    pub show_all_limits: bool,
}

#[derive(Default)]
struct Section {
    detail: Option<String>,
    row: Option<Object>,
    selected: Vec<Object>,
}

fn section(key: &str, provider: &Object, request: &Request, now: Stamp, old: bool, compact: bool) -> Section {
    let state = provider.text("state").unwrap_or("SOURCE_UNAVAILABLE");
    let state = if old && is_measured(state) { "STALE" } else { state };
    let stale = truthy(provider.field("stale")) || state == "STALE";
    let readable = is_measured(state) || state == "RATE_LIMITED";
    let shown = provider.field("windows").objects().filter(|window| {
        let is_listed = !is_extra(window) || request.visibility.field(&pool_key(key, window)).is_true();
        readable && is_listed && plain_number(window.field("used_percent")).is_some()
    });
    let (hidden, visible): (Vec<&Object>, Vec<&Object>) =
        shown.partition(|window| is_hidden(request.visibility, &pool_key(key, window)));
    let entries: Vec<Object> = visible.into_iter().map(|window| window_entry(window, now)).collect();
    // Every usable window was hidden by choice; drop non-error states so "?" is not read as a failure.
    let is_main = |entry: &&Object| !entry.field("hidden").is_true();
    let skip = !compact || (!hidden.is_empty() && !entries.iter().any(|entry| is_main(&entry)) && is_measured(state));
    let label = match key {
        "claude" => "Claude".to_owned(),
        "codex" => "Codex".to_owned(),
        "gemini" => "Gemini".to_owned(),
        "copilot" => "Copilot".to_owned(),
        _ => one_line(first_truthy([provider.field("label")]), key),
    };
    let mark = if stale { " [stale]" } else { "" };
    let heading = format!("{label}: {state}{mark}");
    let mut section = Section::default();
    if request.show_all_limits {
        let mut lines = vec![single_line(&heading.as_str().into())];
        if !is_absent(state) {
            let rows = read_limit_meters(provider);
            let rows = rows.iter().filter(|row| !is_hidden(request.visibility, &pool_key(key, row)));
            lines.extend(rows.map(|row| limit_line(provider, key, row, now, stale)));
        }
        if lines.len() > 1 || (!skip && !is_measured(state)) {
            section.detail = Some(lines.join("\n"));
        }
    } else if !entries.is_empty() || !skip {
        let lines: Vec<&str> = entries.iter().filter_map(|entry| entry.text("text")).collect();
        section.detail = Some(format!("{heading}\n{}", lines.join("\n")));
    }
    if skip {
        return section;
    }
    let both = request.window == "both";
    let is_selected = |entry: &&Object| {
        let kind = entry.text("kind");
        is_main(entry) && if both { matches!(kind, Some("session" | "weekly")) } else { kind == Some(request.window) }
    };
    section.selected = entries.iter().filter(is_selected).cloned().collect();
    let bit = |entry: &Object| {
        let prefix = match entry.text("kind") {
            _ if !both => "",
            Some("session") => "S ",
            _ => "W ",
        };
        let percent = quota_percent(percent_of(entry), entry.field("estimated").is_true());
        format!("{prefix}{percent} · {}", entry.text("remaining").unwrap_or_default())
    };
    let bits: Vec<String> = section.selected.iter().map(bit).collect();
    let short = short_name(key).map_or_else(|| key.to_uppercase(), str::to_owned);
    let bits = if bits.is_empty() { "?".to_owned() } else { bits.join(" / ") };
    section.row = Some(obj! {
        "id" => key, "label" => label, "short" => &short, "plan" => raw_text(provider.field("plan")),
        "percentage" => highest(section.selected.iter()), "text" => format!("{short} {bits}{mark}"),
        "state" => state, "stale" => stale, "windows" => entries,
    });
    section
}

pub fn report(snapshot: &Object, request: &Request, now: Stamp) -> Object {
    let old = snapshot_is_old(snapshot, now);
    let mut records = Object::new();
    for provider in snapshot.field("providers").objects() {
        if let Some(id) = provider.text("id").filter(|id| !strip(id).is_empty()) {
            records.set(id, provider.clone());
        }
    }
    let state = |key: &str| records.field(key).text("state");
    let is_default = |key: &str| state(key).is_some_and(is_measured);
    let known = || records.iter().map(|(key, _)| key.to_owned());
    let providers = request.providers.clone().unwrap_or_else(|| {
        known().filter(|key| is_default(key) || (request.show_all_limits && !state(key).is_some_and(is_absent))).collect()
    });
    let empty = Object::new();
    let sections: Vec<Section> = providers
        .iter()
        .map(|key| {
            let provider = records.field(key).as_object().unwrap_or(&empty);
            section(key, provider, request, now, old, request.providers.is_some() || is_default(key))
        })
        .collect();
    let percentage = highest(sections.iter().flat_map(|section| &section.selected));
    let severity = match plain_number(&percentage) {
        Some(used) if used >= 80.0 => "crit",
        Some(used) if used >= 50.0 => "warn",
        _ => "ok",
    };
    let details: Vec<&str> = sections.iter().filter_map(|section| section.detail.as_deref()).collect();
    let tooltip = details.join("\n\n");
    let rows: Vec<Object> = sections.into_iter().filter_map(|section| section.row).collect();
    let line = rows.iter().filter_map(|row| row.text("text")).collect::<Vec<_>>().join(" | ");
    obj! {
        "text" => if line.is_empty() { "Quota ?" } else { &line }, "tooltip" => tooltip, "class" => severity,
        "percentage" => percentage, "providers" => rows, "generated_at" => raw_text(snapshot.field("generated_at")),
    }
}

fn escape_markup(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    text.replace('"', "&quot;").replace('\'', "&#x27;")
}

pub fn render(format: &str, providers: Option<Vec<String>>, window: &str) -> String {
    let stored = read_object(&data_path("snapshot.json")).unwrap_or_default();
    let mut snapshot = if stored.field("providers").as_array().is_some() { stored } else { Object::new() };
    let settings = desktop_settings();
    if setting_enabled(&settings, "privacy", "hide_account") {
        snapshot = private_snapshot(&snapshot, true);
    }
    let visibility = settings.field("limitVisibility");
    let show_all_limits = settings.field("showExtraWindows").is_true();
    let result = report(&snapshot, &Request { providers, window, visibility, show_all_limits }, Stamp::now());
    let text = match format {
        "json" => json::compact(&result.into(), false),
        "waybar" => {
            let escaped = |key: &str| escape_markup(result.text(key).unwrap_or_default());
            let result = obj! {
                "text" => escaped("text"), "tooltip" => escaped("tooltip"), "class" => result.field("class"),
                "percentage" => result.field("percentage"),
            };
            json::compact(&result.into(), false)
        }
        _ => result.text("text").unwrap_or_default().replace('\n', " "),
    };
    let text = text.replace(LONE_SURROGATE, "\u{fffd}");
    match format {
        "polybar" => text.replace("%{", "%%{"),
        "i3blocks" => format!("{text}\n{text}"),
        _ => text,
    }
}
