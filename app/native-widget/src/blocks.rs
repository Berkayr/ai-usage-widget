//! The history of one provider, or of all tools together, as blocks to draw from top to bottom.

use quotacore::json::{Object, Value};
use quotacore::time::Day;
use quotacore::value::{nonblank, plain_number, truthy};
use slint::{Color, ModelRc, SharedString, VecModel};

use crate::look::Look;
use crate::model::NAMES;
use crate::providers::base_id;
use crate::usage::{self, Now, Row, history_of, named, positive, short, total};
use crate::{Block, BlockKind, Fill, Mark};

pub const RANGES: [(usize, &str); 5] = [(1, "Today"), (7, "7 days"), (30, "30 days"), (90, "3 months"), (180, "6 months")];

/// What decides how a history is shown, besides the history.
pub struct Scene<'a> {
    pub settings: &'a Object,
    pub look: &'a Look,
    pub now: Now,
    pub days: usize,
    pub is_panel: bool,
    /// The day whose details are open.
    pub day: Option<Day>,
}

/// A provider with token history, and its days.
struct Tool<'a> {
    name: &'a str,
    history: &'a Object,
    tone: Color,
    rows: Vec<Row>,
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

fn words(kind: BlockKind, top: f32, text: impl Into<SharedString>) -> Block {
    Block { kind, top, text: text.into(), ..Block::default() }
}

fn marks(kind: BlockKind, top: f32, marks: Vec<Mark>) -> Block {
    Block { kind, top, marks: model(marks), ..Block::default() }
}

fn mark(label: impl Into<SharedString>, tone: Color) -> Mark {
    Mark { label: label.into(), tone, ..Mark::default() }
}

/// A label over a value, whose part after a dot becomes a note.
fn stat(label: &str, value: &str) -> Mark {
    let (value, note) = value.split_once(" · ").unwrap_or((value, ""));
    Mark { label: label.into(), value: value.into(), note: note.into(), ..Mark::default() }
}

pub fn name(provider: &Object) -> &str {
    nonblank(provider.field("label")).or(provider.text("id")).unwrap_or("Provider")
}

/// The color of a provider, also for its history.
pub fn tone(provider: &Object, index: usize, look: &Look) -> Color {
    look.series(NAMES.iter().position(|(id, ..)| *id == base_id(provider)).unwrap_or(index))
}

/// Bars that end at the bottom; the parts of a bar lie on each other from there.
fn bars(columns: &[Vec<(f64, Color)>]) -> Vec<Fill> {
    let height = |column: &Vec<(f64, Color)>| column.iter().map(|(value, _)| value).sum::<f64>();
    let most = columns.iter().map(height).fold(1.0, f64::max);
    let width = 1.0 / columns.len().max(1) as f32;
    let mut fills = Vec::new();
    for (index, column) in columns.iter().enumerate() {
        let mut top = 1.0;
        for (value, tone) in column.iter().filter(|(value, _)| *value > 0.0) {
            let part = (value / most) as f32;
            top -= part;
            fills.push(Fill { x: index as f32 * width, y: top, w: width, h: part, tone: *tone });
        }
    }
    fills
}

/// The line below the days that are known.
fn ground(rows: &[Row]) -> Vec<Fill> {
    let width = 1.0 / rows.len().max(1) as f32;
    let mut runs: Vec<Fill> = Vec::new();
    for (index, _) in rows.iter().enumerate().filter(|(_, row)| row.tokens.is_some()) {
        let x = index as f32 * width;
        match runs.last_mut() {
            Some(run) if index > 0 && rows[index - 1].tokens.is_some() => run.w = x + width - run.x,
            _ => runs.push(Fill { x, w: width, y: 1.0, ..Fill::default() }),
        }
    }
    runs
}

fn day_name(row: &Row) -> SharedString {
    let value = match row.tokens {
        None => "No data".into(),
        Some(tokens) => {
            let note = if row.is_local {
                " · local only"
            } else if row.is_partial {
                " · partial"
            } else {
                ""
            };
            short(tokens) + note
        }
    };
    format!("{} · {value}", row.day.iso()).into()
}

fn day_chart(rows: &[Row], tones: &[Color], own: Color, is_selectable: bool, scene: &Scene) -> Block {
    let columns: Vec<_> = rows
        .iter()
        .map(|row| {
            let tokens = row.tokens.unwrap_or(0.0);
            let mut parts: Vec<_> = row.parts.iter().copied().zip(tones.iter().copied()).collect();
            let rest = tokens - row.parts.iter().sum::<f64>();
            parts.push((rest.max(0.0), tones.get(parts.len()).copied().unwrap_or(own)));
            parts
        })
        .collect();
    let gap = match rows.len() {
        _ if is_selectable => 0.0,
        ..=30 => 2.0,
        _ => 0.5,
    };
    let selected = rows.iter().position(|row| is_selectable && Some(row.day) == scene.day);
    Block {
        kind: BlockKind::Plot,
        top: 10.4,
        height: 96.0,
        gap,
        fills: model(bars(&columns)),
        ground: model(ground(rows)),
        names: model(rows.iter().map(day_name).collect()),
        text: rows.first().map(|row| row.day.iso()[5..].into()).unwrap_or_default(),
        end: rows.last().map(|row| row.day.iso()[5..].into()).unwrap_or_default(),
        is_selectable,
        selected: selected.map_or(-1, |index| index as i32),
        ..Block::default()
    }
}

fn hour_chart(hours: &[Vec<(f64, Color)>], scene: &Scene) -> Block {
    let total = |hour: &Vec<(f64, Color)>| hour.iter().map(|(tokens, _)| tokens).sum();
    let names = hours.iter().enumerate().map(|(hour, parts)| format!("{hour:02}:00 · {}", short(total(parts))).into());
    Block {
        kind: BlockKind::Plot,
        top: 8.0,
        height: 96.0,
        gap: 2.0,
        fills: model(bars(hours)),
        ground: model(vec![Fill { y: 1.0, w: 1.0, ..Fill::default() }]),
        names: model(names.collect()),
        text: "00:00".into(),
        end: format!("{:02}:00", scene.now.hour).into(),
        selected: -1,
        ..Block::default()
    }
}

fn stats(today: String, rows: &[Row], days: usize) -> Block {
    let last = |days: usize| &rows[rows.len().saturating_sub(days)..];
    let mut list = vec![stat("Today", &today), stat("7d", &total(last(7))), stat("30d", &total(last(30)))];
    if days > 30 {
        list.extend(RANGES.iter().find(|range| range.0 == days).map(|range| stat(range.1, &total(rows))));
    }
    marks(BlockKind::Stats, 10.4, list)
}

const NO_PRICE: &str = " · API price unavailable";

/// Whether costs are wanted and the source had a price table.
fn has_prices(rows: &[&Object], history: &Object, scene: &Scene) -> bool {
    scene.settings.field("historyCost") != &Value::Bool(false)
        && (truthy(history.field("prices_as_of")) || rows.iter().any(|row| plain_number(row.field("cost")).is_some()))
}

/// Shares of a whole next to each other, with a legend.
fn shares(history: &Object, scene: &Scene) -> Vec<Block> {
    let models = named(history, "models", "model");
    if models.is_empty() || scene.settings.field("historyModels") == &Value::Bool(false) {
        return Vec::new();
    }
    let tokens = |model: &&Object| positive(model.field("tokens"));
    let whole = models.iter().map(tokens).sum::<f64>().max(1.0);
    let has_prices = has_prices(&models, history, scene);
    let (mut x, mut fills, mut legend) = (0.0, Vec::new(), Vec::new());
    for (index, model) in models.iter().enumerate() {
        let (part, tone) = (tokens(model) / whole, scene.look.series(index));
        fills.push(Fill { x, y: 0.0, w: part as f32, h: 1.0, tone });
        x += part as f32;
        let cost = match plain_number(model.field("cost")).filter(|_| has_prices) {
            Some(cost) => format!(" · ≈ {}", usage::money(cost)),
            None if has_prices && tokens(model) > 0.0 => NO_PRICE.into(),
            None => String::new(),
        };
        let name = model.text("model").unwrap_or_default();
        legend.push(mark(format!("{name} {}%{cost}", (part * 100.0).round()), tone));
    }
    vec![
        words(BlockKind::Heading, 12.8, "Models · all available history"),
        Block { kind: BlockKind::Shares, top: 6.4, height: 8.0, gap: 2.0, fills: model(fills), selected: -1, ..Block::default() },
        marks(BlockKind::Legend, 8.0, legend),
    ]
}

fn heat(history: &Object, tone: Color) -> Option<Block> {
    let days = history.field("heatmap").as_array()?;
    let value =
        |day: usize, hour: usize| days.get(day).and_then(Value::as_array).and_then(|hours| hours.get(hour)).map_or(0.0, positive);
    let cells: Vec<_> = (0..7).flat_map(|day| (0..24).map(move |hour| (day, hour))).collect();
    let most = cells.iter().map(|(day, hour)| value(*day, *hour)).fold(1.0, f64::max);
    let fills = cells.into_iter().map(|(day, hour)| Fill {
        x: hour as f32 / 24.0,
        y: day as f32,
        w: 1.0 / 24.0,
        tone: tone.with_alpha(0.12 + 0.88 * (value(day, hour) / most).sqrt() as f32),
        ..Fill::default()
    });
    Some(Block { kind: BlockKind::Heat, top: 6.4, gap: 2.0, fills: model(fills.collect()), selected: -1, ..Block::default() })
}

fn computers(machines: &[&Object], history: &Object, scene: &Scene) -> Vec<Block> {
    let cost = |machine: &Object| plain_number(machine.field("cost"));
    let has_prices = has_prices(machines, history, scene);
    let line = |machine: &&Object| {
        let tokens = positive(machine.field("tokens"));
        let row = Row {
            day: scene.now.day,
            tokens: Some(tokens),
            is_local: true,
            is_partial: false,
            cost: cost(machine),
            unpriced: plain_number(machine.field("unpriced_tokens")),
            parts: Vec::new(),
        };
        let price = match usage::price(&[row]).filter(|_| has_prices) {
            Some(price) => format!(" · {price}"),
            None if has_prices && tokens > 0.0 => NO_PRICE.into(),
            None => String::new(),
        };
        words(BlockKind::Text, 8.0, format!("{} · {}{price}", machine.text("id").unwrap_or_default(), short(tokens)))
    };
    let mut blocks = vec![words(BlockKind::Heading, 12.8, "Computers · all available history")];
    blocks.extend(machines.iter().map(line));
    blocks
}

/// Highest percentages of the last two weeks, if they are from today.
fn quota(provider: &Object, scene: &Scene) -> Vec<Block> {
    let summary = provider.field("quota_history");
    let peaks: Vec<&Object> = summary.field("daily_peaks").objects().collect();
    if !has_quota(provider, scene.now.day) {
        return Vec::new();
    }
    let used = |row: &Object| plain_number(row.field("used_percent"));
    let percent = |value: Option<f64>| value.map_or("No data".into(), |value| format!("{}%", usage::rounded(value, 1)));
    let field = |key: &str| percent(plain_number(summary.field(key)));
    let days = |count: f64| format!("{count} {}", if count == 1.0 { "day" } else { "days" });
    let streak = |key: &str| days(plain_number(summary.field(key)).unwrap_or(0.0));
    let peak = summary.field("peak").as_object();
    let highest =
        peak.map_or("No data".into(), |peak| format!("{} · {}", percent(used(peak)), peak.text("date").unwrap_or_default()));
    let boxes = vec![
        stat("14d avg", &field("average")),
        stat("14d peak", &highest),
        stat("Today", &field("today")),
        stat("Streak", &streak("current_streak")),
        stat("180d best", &streak("best_streak")),
    ];

    let mut week = format!("Average daily peak this week {}", field("this_week"));
    let measured = plain_number(summary.field("this_week_days")).filter(|count| (1.0..=7.0).contains(count));
    if let Some(count) = measured.filter(|_| plain_number(summary.field("this_week")).is_some()) {
        week += &format!(" ({count} measured {})", if count == 1.0 { "day" } else { "days" });
    }
    // Only weekdays that were measured in both weeks.
    let passed = scene.now.day.weekday().rem_euclid(7) as usize + 1;
    let pairs = (0..passed).filter_map(|back| Some(used(peaks.get(back)?)? - used(peaks.get(back + 7)?)?));
    let changes: Vec<f64> = pairs.collect();
    if !changes.is_empty() {
        let change = changes.iter().sum::<f64>() / changes.len() as f64;
        let points = usage::rounded(change.abs(), 1);
        week += &match points.as_str() {
            "0" => " · Same as the same days last week".into(),
            _ => format!(" · {}{points} pp vs same days last week", if change > 0.0 { "↑" } else { "↓" }),
        };
        week += &format!(" ({})", days(changes.len() as f64));
    }

    let width = 1.0 / peaks.len().max(1) as f32;
    let column = |(index, row): (usize, &&Object)| {
        let x = index as f32 * width;
        match used(row) {
            Some(value) => {
                let h = (value.clamp(0.0, 100.0) / 100.0) as f32;
                Fill { x, y: 1.0 - h.max(0.08), w: width, h: h.max(0.08), tone: scene.look.accent() }
            }
            None => Fill { x: x + width * 0.27, y: 0.92, w: width * 0.45, h: 0.08, tone: scene.look.border() },
        }
    };
    let date = |row: Option<&&Object>| -> SharedString { row.and_then(|row| row.text("date")).unwrap_or_default().into() };
    let name = |row: &&Object| format!("{}: {}", row.text("date").unwrap_or_default(), percent(used(row))).into();
    vec![
        marks(BlockKind::Boxes, 10.4, boxes),
        words(BlockKind::Text, 6.4, week),
        words(BlockKind::Heading, 6.4, "Daily peaks"),
        Block {
            kind: BlockKind::Plot,
            top: 3.2,
            height: 24.0,
            gap: 2.0,
            fills: model(peaks.iter().rev().enumerate().map(column).collect()),
            ground: model(vec![Fill { y: 1.0, w: 1.0, ..Fill::default() }]),
            names: model(peaks.iter().rev().map(name).collect()),
            text: date(peaks.last()),
            end: date(peaks.first()),
            selected: -1,
            ..Block::default()
        },
    ]
}

pub fn has_quota(provider: &Object, today: Day) -> bool {
    let summary = provider.field("quota_history");
    summary.field("daily_peaks").as_array().is_some() && summary.field("as_of").as_str() == Some(today.iso().as_str())
}

/// Everything about one provider.
pub fn provider(provider: &Object, index: usize, scene: &Scene) -> Vec<Block> {
    let mut blocks = quota(provider, scene);
    let Some(history) = history_of(provider) else { return blocks };
    let is_wanted = scene.settings.field("historyMachines").is_true();
    let machines = usage::machines(history, is_wanted);
    let ids: Vec<&str> = machines.iter().filter_map(|machine| machine.text("id")).collect();
    let rows = usage::rows(history, scene.days.max(30), scene.now.day, &ids);
    let shown = &rows[rows.len() - scene.days..];
    let (Some(today), own) = (rows.last(), tone(provider, index, scene.look)) else { return blocks };
    let today_text = usage::today(Some(history), today);
    let is_local = usage::is_scope(history, "local");
    let has_fallback = truthy(history.field("local"));
    let scope = match history.text("source") {
        _ if !is_local && has_fallback => "All devices · ACCOUNT with local fallback",
        _ if !is_local => "All devices · ACCOUNT",
        Some("antigravity-cli-logs") => "Antigravity CLI logs · LOCAL",
        Some("codex-session-logs") => "Codex session logs · LOCAL",
        _ => "Claude Code logs · LOCAL",
    };
    blocks.push(words(BlockKind::Note, 8.0, scope));
    blocks.push(stats(today_text.clone(), &rows, scene.days));

    let tones: Vec<Color> = (0..ids.len()).map(|index| scene.look.series(index)).collect();
    if scene.days > 1 {
        blocks.push(day_chart(shown, &tones, own, false, scene));
    } else if let Some(hours) = usage::hours(history, scene.now) {
        blocks.push(words(BlockKind::Note, 10.4, "Hourly chart · local logs only"));
        blocks.push(hour_chart(&hours.into_iter().map(|tokens| vec![(tokens, own)]).collect::<Vec<_>>(), scene));
    } else if has_fallback || !is_local {
        let text = today.tokens.map_or(today_text, |tokens| format!("{} tokens today", short(tokens)));
        blocks.push(words(BlockKind::Text, 10.4, text));
    } else {
        blocks.push(words(BlockKind::Note, 10.4, "Hourly data unavailable"));
    }
    if is_local && scene.settings.field("historyCost") != &Value::Bool(false) {
        blocks.extend(usage::price(shown).map(|price| words(BlockKind::Text, 12.8, price)));
    }
    if scene.days > 1 && !machines.is_empty() {
        let sums = ids.iter().enumerate().map(|(index, id)| {
            let tokens: f64 = shown.iter().map(|row| row.parts[index]).sum();
            mark(format!("{id} · {}", short(tokens)), tones[index])
        });
        blocks.push(words(BlockKind::Note, 12.8, "Recorded tokens in chart range"));
        blocks.push(marks(BlockKind::Legend, 8.0, sums.collect()));
    }
    blocks.extend(shares(history, scene));
    if scene.is_panel && is_local && scene.settings.field("historyHeatmap") != &Value::Bool(false) {
        let heat = heat(history, own);
        blocks.extend(
            heat.into_iter().flat_map(|heat| [words(BlockKind::Heading, 12.8, "Activity · all available history"), heat]),
        );
    }
    if scene.is_panel && !machines.is_empty() {
        blocks.extend(computers(&machines, history, scene));
    }
    if !is_local {
        let note = match has_fallback {
            true => "When an account total is missing, Codex session logs supply this computer’s recorded tokens.",
            false => "Account totals only. Model, computer and activity breakdowns are unavailable.",
        };
        blocks.push(words(BlockKind::Note, 12.8, note));
    }
    blocks
}

fn tools<'a>(providers: &'a [&'a Object], days: usize, scene: &Scene) -> Vec<Tool<'a>> {
    let tool = |(index, provider): (usize, &&'a Object)| {
        let history = history_of(provider)?;
        let rows = usage::rows(history, days, scene.now.day, &[]);
        Some(Tool { name: name(provider), history, tone: tone(provider, index, scene.look), rows })
    };
    providers.iter().enumerate().filter_map(tool).collect()
}

/// The sum of these providers; those without token history are left out.
pub fn all_tools(providers: &[&Object], scene: &Scene) -> Vec<Block> {
    let tools = tools(providers, scene.days.max(30), scene);
    let series: Vec<Vec<Row>> = tools.iter().map(|tool| tool.rows.clone()).collect();
    let rows = usage::combined(&series);
    let Some(today) = rows.last() else { return Vec::new() };
    let start = rows.len() - scene.days;
    let is_from = |scope: &str| {
        tools.iter().any(|tool| tool.rows[start..].iter().any(|row| usage::row_scope(tool.history, row) == Some(scope)))
    };
    let scope = match (is_from("local"), is_from("account")) {
        (true, true) => "Local + account",
        (true, false) => "Local",
        (false, true) => "Account",
        _ => "No data",
    };
    let mut blocks = vec![words(BlockKind::Note, 8.0, format!("Selected days · {scope}"))];
    blocks.push(stats(usage::today(None, today), &rows, scene.days));

    let hours: Vec<Option<Vec<f64>>> = tools.iter().map(|tool| usage::hours(tool.history, scene.now)).collect();
    let is_hourly = scene.days == 1 && hours.iter().any(Option::is_some);
    let tones: Vec<Color> = tools.iter().map(|tool| tool.tone).collect();
    if is_hourly {
        let has_account = tools.iter().any(|tool| usage::is_scope(tool.history, "account"));
        let more = if has_account { ". Daily totals may include account-wide usage." } else { "" };
        blocks.push(words(BlockKind::Note, 10.4, format!("Hourly chart · local logs only{more}")));
        let hour = |hour: usize| {
            let parts = hours.iter().zip(&tones).filter_map(|(hours, tone)| Some((hours.as_ref()?[hour], *tone)));
            parts.collect::<Vec<_>>()
        };
        blocks.push(hour_chart(&(0..=scene.now.hour).map(hour).collect::<Vec<_>>(), scene));
    } else {
        blocks.push(day_chart(&rows[start..], &tones, scene.look.accent(), scene.is_panel && scene.days > 1, scene));
        let index = rows[start..].iter().position(|row| Some(row.day) == scene.day);
        blocks.extend(index.filter(|_| scene.days > 1).map(|index| day_details(&tools, start + index)));
    }
    let legend = tools.iter().zip(&hours).map(|(tool, hours)| {
        let value = match scene.days {
            1 => usage::today(Some(tool.history), &tool.rows[start]),
            _ => total(&tool.rows[start..]),
        };
        let is_missing = is_hourly && hours.is_none();
        let note = if is_missing { " · no hourly data" } else { "" };
        let tone = if is_missing { Color::default() } else { tool.tone };
        mark(format!("{} · {value}{note}", tool.name), tone)
    });
    blocks.push(marks(BlockKind::Legend, 8.0, legend.collect()));
    blocks
}

fn day_details(tools: &[Tool], index: usize) -> Block {
    let rows: Vec<Row> = tools.iter().map(|tool| tool.rows[index].clone()).collect();
    let scopes: Vec<_> = tools.iter().zip(&rows).map(|(tool, row)| usage::row_scope(tool.history, row)).collect();
    let is_mixed = scopes.contains(&Some("local")) && scopes.contains(&Some("account"));
    let list = tools.iter().zip(&rows).zip(&scopes).map(|((tool, row), scope)| Mark {
        label: tool.name.into(),
        value: usage::total_as(std::slice::from_ref(row), usage::full).into(),
        note: match scope {
            Some("local") => "Local logs".into(),
            Some(_) => "Account-wide".into(),
            None => SharedString::new(),
        },
        tone: tool.tone,
    });
    let count = rows.first().map_or(String::new(), |row| row.day.iso());
    Block {
        text: format!("Day details · {count}").into(),
        end: format!("Total · {}", usage::total_as(&rows, usage::full)).into(),
        note: if is_mixed { "Total mixes account-wide and local counts.".into() } else { SharedString::new() },
        ..marks(BlockKind::Day, 8.0, list.collect())
    }
}

/// Two weeks at the bottom of a card.
pub fn summary(provider: &Object, index: usize, scene: &Scene) -> Vec<Block> {
    let Some(history) = history_of(provider) else { return Vec::new() };
    let rows = usage::rows(history, 14, scene.now.day, &[]);
    let chart = day_chart(&rows, &[], tone(provider, index, scene.look), false, scene);
    let today = usage::today(Some(history), &rows[13]);
    let scope = if usage::is_scope(history, "local") { "LOCAL" } else { "ACCOUNT" };
    let label = format!("Today {today} · 7d {}", total(&rows[7..]));
    vec![
        Block { top: 8.0, height: 24.0, text: SharedString::new(), end: SharedString::new(), ..chart },
        Block { end: scope.into(), ..words(BlockKind::Split, 6.4, label) },
    ]
}

/// One line about several tools.
pub fn total_line(providers: &[&Object], scene: &Scene) -> String {
    let series: Vec<Vec<Row>> = tools(providers, 7, scene).into_iter().map(|tool| tool.rows).collect();
    if series.len() < 2 {
        return String::new();
    }
    let rows = usage::combined(&series);
    format!("All tools · Today {} · 7d {}", total(&rows[6..]), total(&rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::Desktop;
    use quotacore::json::parse;
    use slint::Model;

    const TODAY: Day = Day(20_000);

    fn texts(blocks: &[Block]) -> Vec<String> {
        let marks = |block: &Block| -> Vec<String> {
            block.marks.iter().map(|mark| format!("{}={}/{}", mark.label, mark.value, mark.note)).collect()
        };
        blocks.iter().map(|block| format!("{:?} {} {}", block.kind, block.text, marks(block).join(" ")).trim().into()).collect()
    }

    fn providers() -> Vec<Object> {
        let day = |back: i64| Day(TODAY.0 - back).iso();
        let text = format!(
            r#"[{{"id":"claude","label":"Claude Code","quota_history":{{"as_of":"{0}","average":43.25,"peak":{{"date":"{1}","used_percent":88}},
                "today":41.5,"current_streak":1,"best_streak":8,"this_week":38,"this_week_days":2,
                "daily_peaks":[{{"date":"{0}","used_percent":40}},{{"date":"{1}","used_percent":null}}]}},
              "history":{{"scope":"local","daily":[{{"date":"{0}","tokens":1500,"cost":2,"unpriced_tokens":0}},{{"date":"{1}","tokens":500,"partial":true}}],
                "models":[{{"model":"a","tokens":3,"cost":1}},{{"model":"b","tokens":1}}],"heatmap":[[1]]}}}},
             {{"id":"codex","label":"OpenAI Codex","history":{{"scope":"account","daily":[{{"date":"{1}","tokens":1000}}]}}}}]"#,
            day(0),
            day(1)
        );
        parse(&text).unwrap().objects().cloned().collect()
    }

    fn with_scene<T>(days: usize, day: Option<Day>, check: impl Fn(&Scene) -> T) -> T {
        let settings = Object::new();
        let look = Look::of(&settings, &Desktop::default());
        check(&Scene { settings: &settings, look: &look, now: Now { day: TODAY, hour: 9 }, days, is_panel: true, day })
    }

    #[test]
    fn a_provider_shows_what_its_history_knows() {
        let shown = with_scene(30, None, |scene| texts(&provider(&providers()[0], 0, scene)));
        assert_eq!(
            shown,
            [
                "Boxes  14d avg=43.3%/ 14d peak=88%/2024-10-03 Today=41.5%/ Streak=1 day/ 180d best=8 days/",
                "Text Average daily peak this week 38% (2 measured days)",
                "Heading Daily peaks",
                "Plot 2024-10-03",
                "Note Claude Code logs · LOCAL",
                "Stats  Today=1.5K/ 7d=2K/partial 30d=2K/partial",
                "Plot 09-05",
                "Text ≈ $2.00 at API prices · coverage unknown",
                "Heading Models · all available history",
                "Shares",
                "Legend  a 75% · ≈ $1.00=/ b 25% · API price unavailable=/",
                "Heading Activity · all available history",
                "Heat",
            ]
        );
    }

    #[test]
    fn models_without_an_api_price_say_so_unlike_models_that_cost_nothing() {
        let labels = |settings: &str, history: &str| -> Vec<String> {
            let (settings, history) = (parse(settings).unwrap(), parse(history).unwrap());
            let settings = settings.as_object().unwrap();
            let look = Look::of(settings, &Desktop::default());
            let scene = Scene { settings, look: &look, now: Now { day: TODAY, hour: 9 }, days: 7, is_panel: true, day: None };
            let blocks = shares(history.as_object().unwrap(), &scene);
            blocks[2].marks.iter().map(|mark| mark.label.into()).collect()
        };
        let priced = r#"{"prices_as_of":"2026-10-06","models":[{"model":"priced","tokens":50,"cost":1.5},
            {"model":"unpriced","tokens":30,"cost":null},{"model":"free","tokens":20,"cost":0},{"model":"unused","tokens":0,"cost":null}]}"#;
        let plain = ["priced 50%", "unpriced 30%", "free 20%", "unused 0%"];
        assert_eq!(
            labels("{}", priced),
            ["priced 50% · ≈ $1.50", "unpriced 30% · API price unavailable", "free 20% · ≈ $0.00", "unused 0%"]
        );
        assert_eq!(labels(r#"{"historyCost":false}"#, priced), plain);
        let no_table = r#"{"prices_as_of":null,"models":[{"model":"priced","tokens":50,"cost":null},
            {"model":"unpriced","tokens":30,"cost":null},{"model":"free","tokens":20,"cost":null},{"model":"unused","tokens":0,"cost":null}]}"#;
        assert_eq!(labels("{}", no_table), plain);
    }

    #[test]
    fn tools_are_added_up_day_by_day() {
        let all = providers();
        let list: Vec<&Object> = all.iter().collect();
        let shown = with_scene(7, Some(Day(TODAY.0 - 1)), |scene| texts(&all_tools(&list, scene)));
        assert_eq!(shown[0], "Note Selected days · Local + account");
        assert_eq!(shown[1], "Stats  Today=1.5K/partial 7d=3K/partial 30d=3K/partial");
        assert_eq!(
            shown[3],
            "Day Day details · 2024-10-03 Claude Code=500 tokens · partial/Local logs OpenAI Codex=1,000 tokens/Account-wide"
        );
        assert_eq!(with_scene(7, None, |scene| total_line(&list, scene)), "All tools · Today 1.5K · partial · 7d 3K · partial");
    }
}
