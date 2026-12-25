//! Where the usage history appears and what the user opened, as `mountHistory` of the web widget.

use std::cell::RefCell;
use std::rc::Rc;

use quotacore::json::{Object, Value};
use quotacore::paths::desktop_settings_path;
use quotacore::time::{Day, Stamp};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::blocks::{self, RANGES, Scene};
use crate::look::Look;
use crate::shape;
use crate::usage::{Now, history_of};
use crate::{Block, BlockKind, Card, Panel, Widget, settings};

/// The panel, in design pixels.
pub const PANEL: f32 = 360.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Off,
    Card,
    Under,
    Panel,
}

pub fn mode(settings: &Object) -> Mode {
    match settings.text("historyMode") {
        _ if settings.field("historyEnabled") == &Value::Bool(false) => Mode::Off,
        Some("under") => Mode::Under,
        Some("panel") => Mode::Panel,
        _ => Mode::Card,
    }
}

pub fn is_panel_left(settings: &Object) -> bool {
    match settings.text("position") {
        Some("Free") => crate::placement::ratios(settings).0 >= 0.5,
        position => !position.is_some_and(|position| position.ends_with("left")),
    }
}

/// What the user opened; the settings hold everything else.
pub struct History {
    /// The provider of the open card.
    card: Option<String>,
    /// The provider that the panel shows alone; None for all tools.
    provider: Option<String>,
    days: usize,
    day: Option<Day>,
    /// What the panel lists, in its order.
    choices: Vec<Option<String>>,
    is_changed: bool,
}

impl Default for History {
    fn default() -> Self {
        Self { card: None, provider: None, days: 30, day: None, choices: Vec::new(), is_changed: false }
    }
}

/// The history to draw around the cards.
#[derive(Default)]
pub struct View {
    pub has_toggle: bool,
    pub panel: Option<Panel>,
    pub total: String,
    /// The room it needs besides the cards, in design pixels.
    pub height: f32,
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

impl History {
    /// True once after something was opened or closed.
    pub fn take_change(&mut self) -> bool {
        std::mem::take(&mut self.is_changed)
    }

    /// Adds the history to the cards of these providers.
    pub fn view(&mut self, providers: &[Object], cards: &mut [Card], settings: &Object, look: &Look, now: Stamp) -> View {
        let mode = mode(settings);
        let scene = Scene { settings, look, now: Now::of(now), days: 30, is_panel: false, day: None };
        let has_quota = |provider: &Object| mode != Mode::Under && blocks::has_quota(provider, scene.now.day);
        let is_known = |provider: &&Object| mode != Mode::Off && (history_of(provider).is_some() || has_quota(provider));
        let known: Vec<&Object> = providers.iter().filter(is_known).collect();
        if known.is_empty() {
            return View::default();
        }
        if mode == Mode::Panel {
            let is_open = settings.field("historyPanelOpen").is_true();
            let scene = Scene { days: self.days, is_panel: true, day: self.day, ..scene };
            return View { has_toggle: true, panel: is_open.then(|| self.panel(&known, &scene)), ..View::default() };
        }
        if shape::is_round(shape::of(settings)) {
            // Nothing opens inside of these.
            return View::default();
        }
        let mut is_open = false;
        for (index, (provider, card)) in providers.iter().zip(cards).enumerate().filter(|(_, (provider, _))| is_known(provider)) {
            let shown = match mode {
                Mode::Under => blocks::summary(provider, index, &scene),
                _ => {
                    card.can_open = true;
                    card.is_open = self.card.as_deref() == provider.text("id");
                    if card.is_open { blocks::provider(provider, index, &scene) } else { Vec::new() }
                }
            };
            if !shown.is_empty() {
                is_open = true;
                card.weight = if mode == Mode::Under { 1.35 } else { 2.0 };
                card.history = model(shown);
            }
        }
        let total = if is_open { blocks::total_line(&known, &scene) } else { String::new() };
        let height = if !is_open {
            0.0
        } else if mode == Mode::Under {
            160.0
        } else {
            200.0
        };
        View { total, height, ..View::default() }
    }

    fn panel(&mut self, known: &[&Object], scene: &Scene) -> Panel {
        let has_total = known.iter().filter(|provider| history_of(provider).is_some()).count() >= 2;
        let id = |provider: &Object| provider.text("id").map(str::to_owned);
        let is_stacked = scene.settings.text("historyPanelLayout") != Some("single");
        let mut choices: Vec<(Option<String>, &str)> =
            known.iter().map(|provider| (id(provider), blocks::name(provider))).collect();
        if has_total {
            choices.insert(0, (None, "All tools"));
        }
        let chosen = choices.iter().position(|(id, _)| *id == self.provider).unwrap_or(0);
        let details = |choice: &Option<String>| {
            let found = known.iter().enumerate().find(|(_, provider)| id(provider) == *choice);
            found.map_or_else(|| blocks::all_tools(known, scene), |(index, provider)| blocks::provider(provider, index, scene))
        };
        let mut shown = Vec::new();
        if is_stacked {
            for (index, (choice, name)) in choices.iter().enumerate() {
                if index > 0 {
                    shown.push(Block { kind: BlockKind::Rule, top: 16.0, ..Block::default() });
                }
                let top = if index > 0 { 16.0 } else { 8.0 };
                shown.push(Block { kind: BlockKind::Title, top, text: (*name).into(), ..Block::default() });
                shown.extend(details(choice));
            }
        } else {
            shown = details(&choices[chosen].0);
        }
        let has_chart = if is_stacked {
            has_total || known.iter().any(|provider| history_of(provider).is_some())
        } else {
            choices[chosen].0.is_none()
                || known.iter().any(|provider| id(provider) == choices[chosen].0 && history_of(provider).is_some())
        };
        let names = choices.iter().map(|(_, name)| SharedString::from(*name)).collect();
        self.choices = choices.into_iter().map(|(id, _)| id).collect();
        Panel {
            blocks: model(shown),
            choices: model(if is_stacked { Vec::new() } else { names }),
            choice: chosen as i32,
            has_ranges: has_chart,
            range: RANGES.iter().position(|range| range.0 == self.days).map_or(-1, |index| index as i32),
        }
    }

    fn select_day(&mut self, slot: i32, now: Stamp) {
        let today = Now::of(now).day;
        let first = today.0 - self.days as i64 + 1;
        self.day = Some(Day((first + i64::from(slot)).clamp(first, today.0)));
    }

    fn step_day(&mut self, step: i32, now: Stamp) {
        if let Some(day) = self.day {
            let first = Now::of(now).day.0 - self.days as i64 + 1;
            self.select_day((day.0 - first) as i32 + step, now);
        }
    }
}

/// Lets the widget open and close things.
pub fn connect(widget: &Widget) -> Rc<RefCell<History>> {
    let history = Rc::new(RefCell::new(History::default()));
    let change = |edit: fn(&mut History, i32)| {
        let history = history.clone();
        move |value: i32| {
            let mut history = history.borrow_mut();
            edit(&mut history, value);
            history.is_changed = true;
        }
    };
    widget.on_choose_range(change(|history, index| {
        history.days = RANGES.get(index as usize).map_or(30, |range| range.0);
        history.day = None;
    }));
    widget.on_choose_history(change(|history, index| {
        history.provider = history.choices.get(index as usize).cloned().flatten();
    }));
    widget.on_select_day(change(|history, slot| history.select_day(slot, Stamp::now())));
    widget.on_step_day(change(|history, step| history.step_day(step, Stamp::now())));
    widget.on_toggle_card({
        let history = history.clone();
        move |id| {
            let mut history = history.borrow_mut();
            history.card = if history.card.as_deref() == Some(id.as_str()) { None } else { Some(id.into()) };
            history.is_changed = true;
        }
    });
    widget.on_toggle_history({
        let (history, widget) = (history.clone(), widget.as_weak());
        move || {
            let is_open = widget.upgrade().is_some_and(|widget| widget.get_has_panel());
            if let Err(error) = settings::save(&desktop_settings_path(), vec![("historyPanelOpen", (!is_open).into())]) {
                eprintln!("ai-usage-native: the history panel was not saved: {error}");
            }
            history.borrow_mut().is_changed = true;
        }
    });
    history
}

/// The width of the open panel in logical pixels, on a screen with this much room.
pub fn panel_width(zoom: f32, room: f32) -> f32 {
    (PANEL * zoom).min(room / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quotacore::json::parse;
    use slint::Model;

    fn object(text: &str) -> Object {
        parse(text).unwrap().as_object().unwrap().clone()
    }

    fn view(history: &mut History, settings: &str) -> (View, Vec<Card>) {
        let settings = object(settings);
        let snapshot = object(include_str!("../../src/sample-snapshot.json"));
        let providers: Vec<Object> = snapshot.field("providers").objects().cloned().collect();
        let mut cards = vec![Card::default(); providers.len()];
        let look = Look::of(&settings, &Default::default());
        let view = history.view(&providers, &mut cards, &settings, &look, Stamp::parse("2026-10-31T18:42:00+00:00").unwrap());
        (view, cards)
    }

    #[test]
    fn the_settings_choose_where_history_appears() {
        let mut history = History::default();
        let (closed, cards) = view(&mut history, "{}");
        assert_eq!((closed.height, closed.total.as_str(), cards[0].can_open), (0.0, "", true));
        history.card = Some("claude".into());
        let (open, cards) = view(&mut history, "{}");
        assert_eq!((open.height, cards[0].is_open, cards[1].is_open), (200.0, true, false));
        assert!(open.total.starts_with("All tools · Today "));
        let (under, cards) = view(&mut history, r#"{"historyMode":"under"}"#);
        assert_eq!((under.height, cards[0].can_open, cards[1].history.row_count()), (160.0, false, 2));
        let (off, cards) = view(&mut history, r#"{"historyEnabled":false}"#);
        assert!(!off.has_toggle && !cards[0].can_open);
    }

    #[test]
    fn the_panel_shows_everything_or_one_provider() {
        let mut history = History::default();
        let (view_closed, _) = view(&mut history, r#"{"historyMode":"panel"}"#);
        assert!(view_closed.has_toggle && view_closed.panel.is_none());
        let titles = |panel: &Panel| panel.blocks.iter().filter(|block| block.kind == BlockKind::Title).count();
        let all = view(&mut history, r#"{"historyMode":"panel","historyPanelOpen":true}"#).0.panel.unwrap();
        assert_eq!((titles(&all), all.range, all.choices.row_count()), (history.choices.len(), 2, 0));
        history.provider = Some("codex".into());
        let one = r#"{"historyMode":"panel","historyPanelOpen":true,"historyPanelLayout":"single"}"#;
        let one = view(&mut history, one).0.panel.unwrap();
        assert_eq!(one.choices.row_data(one.choice as usize).as_deref(), Some("OpenAI Codex"));
        assert_eq!(titles(&one), 0);
    }

    #[test]
    fn days_are_stepped_within_the_range() {
        let now = Stamp::parse("2026-10-31T12:00:00+00:00").unwrap();
        let mut history = History { days: 7, ..History::default() };
        history.step_day(1, now);
        assert!(history.day.is_none());
        history.select_day(1, now);
        assert_eq!(history.day.unwrap().iso(), "2026-10-26");
        for _ in 0..3 {
            history.step_day(-1, now);
        }
        assert_eq!(history.day.unwrap().iso(), "2026-10-25");
    }
}
