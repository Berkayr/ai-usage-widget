//! What the settings window offers, and what each choice writes to `settings.json`.
//! Only the keys of a choice change; everything else in the file stays as it is.

use std::collections::BTreeSet;
use std::io::{self, ErrorKind};
use std::ops::RangeInclusive;
use std::path::Path;

use quotacore::json::{Object, Value};
use quotacore::paths::{atomic_json, read_object};
use quotacore::value::plain_number;

use crate::style::{self, Meter};
use crate::{custom, look, placement, providers, sizing};

pub const SECTIONS: [&str; 8] = ["Look", "Size & position", "Limits", "Providers", "Quote", "Tray", "Notifications", "History"];

/// A key, with a dot before a key inside a group, and its new value.
pub type Edit = (&'static str, Value);

pub enum Control {
    /// Only text to read.
    Note,
    /// A button that sends a test notification and changes no setting.
    SendTest,
    /// On or off, and what a click writes.
    Toggle(bool, Vec<Edit>),
    /// Labels with what they write; the current one can be a value this window does not offer.
    Choice {
        current: String,
        options: Vec<(String, Vec<Edit>)>,
    },
    Number {
        value: f64,
        range: RangeInclusive<i32>,
        unit: &'static str,
        write: Box<dyn Fn(i32) -> Vec<Edit>>,
    },
}

pub struct Field {
    pub label: String,
    pub control: Control,
}

/// What the user did to a field.
#[derive(Clone, Copy)]
pub enum Input {
    Toggle,
    Choose(usize),
    Slide(f32),
}

impl Field {
    pub fn edits(self, input: Input) -> Vec<Edit> {
        match (self.control, input) {
            (Control::Toggle(_, edits), Input::Toggle) => edits,
            (Control::Choice { mut options, .. }, Input::Choose(index)) if index < options.len() => options.swap_remove(index).1,
            (Control::Number { range, write, .. }, Input::Slide(value)) => {
                write((value.round() as i32).clamp(*range.start(), *range.end()))
            }
            _ => Vec::new(),
        }
    }
}

/// Changes a settings file. A file that cannot be read is left alone.
pub fn save(path: &Path, edits: Vec<Edit>) -> io::Result<()> {
    let mut settings = saved(path)?;
    for (key, value) in edits {
        let Some((group, key)) = key.split_once('.') else {
            settings.set(key, value);
            continue;
        };
        let inner = settings.field(group).as_object().cloned().unwrap_or_default();
        settings.set(group, inner.with(key, value));
    }
    atomic_json(path, &settings.into())
}

/// Gives these keys the values that they had in `before`. The rest of a group may have changed elsewhere since, as
/// `placement` does when the widget is dragged.
pub fn restore(path: &Path, before: &Object, keys: &BTreeSet<&str>) -> io::Result<()> {
    let mut settings = saved(path)?;
    for key in keys {
        let Some((group, key)) = key.split_once('.') else {
            put_back(&mut settings, before, key);
            continue;
        };
        let mut inner = settings.field(group).as_object().cloned().unwrap_or_default();
        put_back(&mut inner, before.field(group).as_object().unwrap_or(&Object::new()), key);
        if inner.is_empty() {
            put_back(&mut settings, before, group);
        } else {
            settings.set(group, inner);
        }
    }
    atomic_json(path, &settings.into())
}

fn put_back(object: &mut Object, before: &Object, key: &str) {
    match before.get(key) {
        Some(value) => object.set(key, value.clone()),
        None => {
            object.remove(key);
        }
    }
}

fn saved(path: &Path) -> io::Result<Object> {
    match read_object(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Object::new()),
        result => result,
    }
}

/// The desktop app writes `x_ratio` and also reads `xRatio`, but refuses a file with both.
fn ratio_keys(settings: &Object) -> [&'static str; 2] {
    let placement = settings.field("placement");
    let key = |other: &str, keys: [&'static str; 2]| keys[usize::from(placement.field(other) != &Value::Null)];
    [key("xRatio", ["placement.x_ratio", "placement.xRatio"]), key("yRatio", ["placement.y_ratio", "placement.yRatio"])]
}

fn free(settings: &Object, (x, y): (f64, f64)) -> Vec<Edit> {
    let [x_key, y_key] = ratio_keys(settings);
    vec![("position", "Free".into()), (x_key, x.into()), (y_key, y.into())]
}

/// Free from where the widget is now.
fn free_here(settings: &Object) -> Vec<Edit> {
    free(settings, placement::ratios(settings))
}

/// After the user dragged the widget.
pub fn moved(settings: &Object, monitor: &str, at: (f64, f64)) -> Vec<Edit> {
    let mut edits = free(settings, at);
    edits.push(("placement.monitor", monitor.into()));
    edits
}

pub fn read<'a>(settings: &'a Object, key: &str) -> &'a Value {
    match key.split_once('.') {
        Some((group, key)) => settings.field(group).field(key),
        None => settings.field(key),
    }
}

struct Form<'a>(&'a Object);

impl Form<'_> {
    fn toggle(&self, label: &str, key: &'static str, default: bool) -> Field {
        let is_on = match read(self.0, key) {
            Value::Bool(value) => *value,
            _ => default,
        };
        Field { label: label.into(), control: Control::Toggle(is_on, vec![(key, (!is_on).into())]) }
    }

    /// Pairs of a value and its label; the first is the default.
    fn choice(&self, label: &str, key: &'static str, options: &[(&str, &str)]) -> Field {
        let value = read(self.0, key).as_str().unwrap_or(options[0].0);
        let known = options.iter().find(|(id, _)| *id == value);
        let current = known.map_or(value, |(_, name)| name).to_owned();
        let options = options.iter().map(|(id, name)| (name.to_string(), vec![(key, Value::from(*id))])).collect();
        Field { label: label.into(), control: Control::Choice { current, options } }
    }

    fn number(&self, label: &str, key: &'static str, default: f64, range: RangeInclusive<i32>, unit: &'static str) -> Field {
        let value = plain_number(read(self.0, key)).unwrap_or(default);
        // The app only reads whole numbers here.
        let write = Box::new(move |value: i32| vec![(key, value.into())]);
        Field { label: label.into(), control: Control::Number { value, range, unit, write } }
    }

    fn look(&self) -> Vec<Field> {
        let theme = style::style(self.0);
        let options = style::THEMES.iter().map(|other| {
            let mut edits = vec![("theme", other.id.into())];
            // A palette belongs to a theme.
            if !look::palettes(self.0, other).iter().any(|(id, _)| Some(id.as_str()) == self.0.text("palette")) {
                edits.push(("palette", look::palettes(self.0, other)[0].0.as_str().into()));
            }
            (other.name.to_owned(), edits)
        });
        let wanted = self.0.text("theme").unwrap_or(theme.id);
        let current = if wanted == theme.id { theme.name.to_owned() } else { format!("{wanted} (shown as {})", theme.name) };
        let theme_field = Field { label: "Theme".into(), control: Control::Choice { current, options: options.collect() } };

        let palettes = look::palettes(self.0, theme);
        let current = palettes.iter().find(|(id, _)| Some(id.as_str()) == self.0.text("palette")).unwrap_or(&palettes[0]);
        let current = current.1.clone();
        let options = palettes.into_iter().map(|(id, name)| {
            // Colors chosen by hand would hide the palette.
            (name, vec![("palette", id.into()), ("accent", Value::Null), ("background", Value::Null)])
        });
        let palette = Field { label: "Palette".into(), control: Control::Choice { current, options: options.collect() } };
        let mut fields = vec![
            theme_field,
            palette,
            self.choice("Appearance", "appearance", &[("auto", "Auto"), ("light", "Light"), ("dark", "Dark")]),
            self.choice("Color mode", "colorMode", &[("calm", "Calm"), ("vivid", "Vivid"), ("mono", "Mono")]),
            self.number("Widget opacity", "widgetOpacity", 100.0, 20..=100, "%"),
            self.number("Background opacity", "backgroundOpacity", 100.0, 0..=100, "%"),
        ];
        if !matches!(theme.meter, Meter::Bar) {
            let options = style::DOT_COUNTS.map(|count| (count.to_string(), vec![("dotCount", count.into())]));
            let current = style::dot_count(self.0).to_string();
            fields.push(Field { label: "Meter segments".into(), control: Control::Choice { current, options: options.into() } });
        }
        fields
    }

    fn size_and_position(&self, monitors: &[String]) -> Vec<Field> {
        const SCREEN: [(&str, f64); 4] = [
            ("Full screen height", 1.0),
            ("3/4 of the screen", 0.75),
            ("Half of the screen", 0.5),
            ("1/3 of the screen", 1.0 / 3.0),
        ];
        let (preset, tune) = sizing::preset(self.0);
        let sized = move |preset: (&'static str, f64), tune: f64| {
            let scale = (preset.1 * tune / 100.0).clamp(10.0, 300.0);
            vec![
                ("sizeMode", "fixed".into()),
                ("sizePreset", preset.0.into()),
                ("fineTune", tune.into()),
                ("scale", scale.into()),
            ]
        };
        let fraction = plain_number(self.0.field("fitFraction")).unwrap_or(1.0);
        let is_screen = self.0.text("sizeMode") == Some("screen");
        let on_screen = SCREEN.iter().find(|(_, part)| (part - fraction).abs() < 1e-6).unwrap_or(&SCREEN[0]);
        let options = sizing::PRESETS.iter().map(|preset| (preset.0.to_owned(), sized(*preset, tune)));
        let screens = SCREEN
            .iter()
            .map(|(name, part)| ((*name).to_owned(), vec![("sizeMode", "screen".into()), ("fitFraction", (*part).into())]));
        let current = if is_screen { on_screen.0 } else { preset.0 }.to_owned();
        let size = Control::Choice { current, options: options.chain(screens).collect() };
        let fine_tune = match is_screen {
            true => self.number("Fine-tune", "fitFineTune", 100.0, 50..=150, "%"),
            false => {
                let write = Box::new(move |value: i32| sized(preset, value.into()));
                Field { label: "Fine-tune".into(), control: Control::Number { value: tune, range: 50..=150, unit: "%", write } }
            }
        };
        let mut fields = vec![
            self.choice(
                "Shape",
                "shape",
                &[
                    ("portrait", "Portrait"),
                    ("landscape", "Landscape"),
                    ("square", "Square"),
                    ("circle", "Circle"),
                    ("pill", "Pill"),
                    ("strip", "Strip"),
                ],
            ),
            Field { label: "Size".into(), control: size },
            fine_tune,
            self.position(),
            self.choice("Layer", "linux.layer", &[("bottom", "On desktop"), ("top", "Above windows")]),
        ];
        if self.0.text("position") == Some("Free") {
            fields.extend(["Horizontal", "Vertical"].into_iter().enumerate().map(|(axis, label)| self.ratio(label, axis)));
            fields.push(self.choice(
                "Snap",
                "placement.snap",
                &[("off", "Off"), ("edges", "Edges & center"), ("grid", "Grid (8 px)")],
            ));
        } else {
            fields.push(self.number("Margin", "linux.margin", 12.0, 8..=64, " px"));
        }
        fields.push(self.toggle("Lock position", "lockPosition", true));
        fields.extend(self.monitor(monitors));
        fields
    }

    fn position(&self) -> Field {
        const FREE: [(&str, (f64, f64)); 3] = [("Top center", (0.5, 0.0)), ("Center", (0.5, 0.5)), ("Bottom center", (0.5, 1.0))];
        let corners = ["Top left", "Top right", "Bottom left", "Bottom right"];
        let corners = corners.map(|corner| (corner.to_owned(), vec![("position", Value::from(corner))]));
        let free = FREE.map(|(name, at)| (name.to_owned(), free(self.0, at)));
        let same = ("Free".to_owned(), free_here(self.0));
        let current = self.0.text("position").unwrap_or("Top right").to_owned();
        Field {
            label: "Position".into(),
            control: Control::Choice { current, options: corners.into_iter().chain(free).chain([same]).collect() },
        }
    }

    /// The position along one axis, in percent of the free room.
    fn ratio(&self, label: &str, axis: usize) -> Field {
        let at = placement::ratios(self.0);
        let key = ratio_keys(self.0)[axis];
        let write = Box::new(move |value: i32| vec![(key, (f64::from(value) / 100.0).into())]);
        let value = if axis == 0 { at.0 } else { at.1 } * 100.0;
        Field { label: label.into(), control: Control::Number { value, range: 0..=100, unit: "%", write } }
    }

    fn monitor(&self, monitors: &[String]) -> Vec<Field> {
        let placement = self.0.field("placement");
        let names = |label: &str, key: &'static str, current: Option<&str>| {
            let auto = ("Auto".to_owned(), vec![(key, Value::Null)]);
            let options = monitors.iter().map(|name| (name.clone(), vec![(key, name.as_str().into())]));
            let current = match current {
                Some(name) if monitors.iter().any(|monitor| monitor == name) => name.to_owned(),
                Some(name) => format!("{name} (disconnected)"),
                None => "Auto".to_owned(),
            };
            Field {
                label: label.into(),
                control: Control::Choice { current, options: std::iter::once(auto).chain(options).collect() },
            }
        };
        let chosen = placement.text("monitor").or(self.0.field("linux").text("monitor"));
        let mut monitor = names("Monitor", "placement.monitor", chosen);
        if let Control::Choice { options, .. } = &mut monitor.control {
            // Older files keep the monitor here.
            options[0].1.push(("linux.monitor", Value::Null));
        }
        let mut fields = vec![monitor];
        if chosen.is_some() {
            let missing =
                [("primary", "Move to first monitor"), ("monitor", "Move to monitor"), ("hide", "Hide until it returns")];
            fields.push(self.choice("When monitor is disconnected", "placement.disconnected", &missing));
        }
        if placement.text("disconnected") == Some("monitor") {
            fields.push(names("Fallback monitor", "placement.fallbackMonitor", placement.text("fallbackMonitor")));
        }
        fields
    }

    /// The ID and the shown name of every provider.
    fn named<'a>(&self, snapshot: &'a Object) -> Vec<(&'a str, String)> {
        let providers = providers::unnamed(snapshot, self.0);
        let label = |id: &str, provider: &Object| provider.text("label").unwrap_or(id).to_owned();
        let ids = snapshot.field("providers").objects().map(|provider| provider.text("id"));
        ids.zip(&providers).filter_map(|(id, provider)| Some((id?, label(id?, provider)))).collect()
    }

    fn providers(&self, snapshot: &Object) -> Vec<Field> {
        const COLLECTION: &str =
            "A hidden provider is still collected. To stop that, quit this widget and open AI Usage with --web.";
        let hidden: Vec<Value> = self.0.field("hiddenProviders").as_array().unwrap_or_default().to_vec();
        self.named(snapshot)
            .into_iter()
            .map(|(id, label)| {
                let is_hidden = hidden.iter().any(|hidden| hidden.as_str() == Some(id));
                let mut left = hidden.clone();
                left.retain(|hidden| hidden.as_str() != Some(id));
                if !is_hidden {
                    left.push(id.into());
                }
                Field { label, control: Control::Toggle(!is_hidden, vec![("hiddenProviders", left.into())]) }
            })
            .chain([Field { label: COLLECTION.into(), control: Control::Note }])
            .collect()
    }

    fn quote(&self) -> Vec<Field> {
        const MODES: [(&str, &str); 5] = [
            ("qotd", "Quote of the day"),
            ("born", "Born on this day"),
            ("died", "Died on this day"),
            ("on-this-day", "On this day"),
            ("mixed", "Mixed"),
        ];
        const PRIVACY: &str = "Off by default. When on, AI Usage contacts en.wikiquote.org (and wikidata.org) once a day. \
            No account or identifiers are sent.";
        vec![
            self.toggle("Show daily quote", "quoteEnabled", false),
            self.choice("Mode", "quoteMode", &MODES),
            self.choice("Position", "quotePosition", &[("bottom", "Bottom"), ("top", "Top")]),
            self.toggle("Show quote navigation", "quoteNavigation", true),
            Field { label: PRIVACY.into(), control: Control::Note },
        ]
    }

    fn history(&self) -> Vec<Field> {
        const LOGS: &str = "Token counts come from the logs that the collector may read. The desktop app grants that permission.";
        let modes = [("card", "Click a card"), ("under", "Under each card"), ("panel", "Side panel")];
        let mut fields =
            vec![self.toggle("Show usage history", "historyEnabled", true), self.choice("Show history", "historyMode", &modes)];
        if self.0.text("historyMode") == Some("panel") {
            fields.push(self.choice(
                "Panel layout",
                "historyPanelLayout",
                &[("stacked", "Stacked"), ("single", "One at a time")],
            ));
        }
        fields.extend([
            self.toggle("API price equivalent", "historyCost", true),
            self.toggle("Model breakdown", "historyModels", true),
            self.toggle("Activity heatmap", "historyHeatmap", true),
            self.toggle("Split by computer", "historyMachines", false),
            Field { label: LOGS.into(), control: Control::Note },
        ]);
        fields
    }

    fn tray(&self, snapshot: &Object) -> Vec<Field> {
        let mut enabled = self.toggle("Tray icon", "tray.enabled", false);
        // Without the icon nothing could bring a hidden widget back.
        if let Control::Toggle(true, edits) = &mut enabled.control {
            edits.push(("tray.hide_widget", false.into()));
        }
        let known = self.named(snapshot);
        let known = known.iter().map(|(id, label)| (*id, label.as_str()));
        let providers: Vec<(&str, &str)> = std::iter::once(("auto", "Auto")).chain(known).collect();
        vec![
            enabled,
            self.choice("Tray provider", "tray.provider", &providers),
            self.choice("Tray style", "tray.style", &[("percent", "Percent"), ("ring", "Ring")]),
            self.toggle("Hide desktop widget (tray only)", "tray.hide_widget", false),
        ]
    }
}

pub fn fields(section: usize, snapshot: &Object, settings: &Object, monitors: &[String]) -> Vec<Field> {
    let form = Form(settings);
    match section {
        0 => form.look().into_iter().chain(custom::colors(settings)).collect(),
        1 => form.size_and_position(monitors),
        2 => vec![
            form.toggle("Show all limits", "showExtraWindows", false),
            form.toggle("Separate cards for model pools", "separatePools", false),
            form.toggle("Show time to limit", "showForecast", true),
            form.toggle("Show even-pace marker", "showPaceMarker", true),
            form.toggle("Show pace difference", "showPaceDelta", false),
            form.toggle("Show local reset time", "localResetTime", false),
            form.toggle("Hide account details", "privacy.hide_account", false),
            form.toggle("Show service status badges", "status_badge.enabled", false),
        ]
        .into_iter()
        .chain(custom::reset_credits(snapshot, settings))
        .collect(),
        3 => form.providers(snapshot),
        4 => form.quote(),
        5 => form.tray(snapshot),
        7 => form.history(),
        _ => vec![
            form.toggle("Enable notifications", "notifications.enabled", false),
            form.toggle("Usage thresholds", "notifications.threshold", false),
            custom::alert_levels(settings),
            form.toggle("Forecast warning", "notifications.forecast", false),
            form.number("Forecast lead time", "notifications.forecast_lead_minutes", 30.0, 0..=240, " min"),
            form.toggle("Quota renewed", "notifications.reset", false),
            form.toggle("Unused quota before reset", "notifications.use_or_lose", false),
        ]
        .into_iter()
        .chain(custom::quiet_hours(settings))
        .chain([Field { label: "Send test notification".into(), control: Control::SendTest }])
        .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quotacore::json::{line, parse};

    const FULL: &str = include_str!("../../../docs/tools/fixtures/full-settings.json");

    fn object(text: &str) -> Object {
        parse(text).unwrap().as_object().unwrap().clone()
    }

    fn press(settings: &Object, section: usize, label: &str, input: Input) -> Vec<Edit> {
        let snapshot = object(include_str!("../../src/sample-snapshot.json"));
        let field = fields(section, &snapshot, settings, &[]).into_iter().find(|field| field.label == label).unwrap();
        field.edits(input)
    }

    #[test]
    fn undo_keeps_where_the_widget_was_dragged_meanwhile() {
        let path = std::env::temp_dir().join(format!("ai-usage-undo-{}.json", std::process::id()));
        let keys = BTreeSet::from(["placement.snap"]);
        for before in [r#"{"placement":{"snap":"off","x_ratio":0.2,"y_ratio":0.4}}"#, "{}"] {
            let opened = object(before);
            std::fs::write(&path, before).unwrap();
            save(&path, vec![("placement.snap", "grid".into())]).unwrap();
            let dragged = moved(&read_object(&path).unwrap(), "DP-2", (0.75, 0.25));
            save(&path, dragged).unwrap();
            restore(&path, &opened, &keys).unwrap();
            let after = read_object(&path).unwrap();
            assert_eq!((after.text("position"), placement::ratios(&after)), (Some("Free"), (0.75, 0.25)));
            assert_eq!(after.field("placement").text("monitor"), Some("DP-2"));
            assert_eq!(after.field("placement").field("snap"), opened.field("placement").field("snap"));
            // Without a drag the file is as it was.
            std::fs::write(&path, before).unwrap();
            save(&path, vec![("placement.snap", "grid".into())]).unwrap();
            restore(&path, &opened, &keys).unwrap();
            assert_eq!(line(&read_object(&path).unwrap().into()), line(&opened.into()));
        }
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_change_keeps_everything_else_in_the_file() {
        let path = std::env::temp_dir().join(format!("ai-usage-settings-{}.json", std::process::id()));
        let extra = FULL.replacen('{', r#"{"fromTheFuture": {"a": [1, 2.50]}, "#, 1);
        std::fs::write(&path, &extra).unwrap();
        let settings = object(&extra);
        save(&path, press(&settings, 0, "Widget opacity", Input::Slide(20.4))).unwrap();
        save(&path, press(&settings, 5, "Tray icon", Input::Toggle)).unwrap();
        let mut expected = settings.clone().with("widgetOpacity", 20);
        let tray = expected.field("tray").as_object().unwrap().clone();
        expected.set("tray", tray.with("enabled", false).with("hide_widget", false));
        assert_eq!(line(&read_object(&path).unwrap().into()), line(&expected.into()));
        restore(&path, &settings, &BTreeSet::from(["widgetOpacity", "tray.enabled", "tray.hide_widget"])).unwrap();
        assert_eq!(line(&read_object(&path).unwrap().into()), line(&settings.into()));

        std::fs::write(&path, "{ broken").unwrap();
        assert!(save(&path, vec![("theme", "system".into())]).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ broken");
        std::fs::remove_file(&path).unwrap();
        save(&path, vec![("privacy.hide_account", true.into())]).unwrap();
        assert!(read_object(&path).unwrap().field("privacy").field("hide_account").is_true());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn choices_write_what_belongs_together() {
        let settings =
            object(r#"{"theme":"system","palette":"quiet-teal","sizePreset":"Large","hiddenProviders":["codex","x~y"]}"#);
        let written =
            |edits: Vec<Edit>| edits.into_iter().map(|(key, value)| format!("{key}={}", line(&value))).collect::<Vec<_>>();
        assert_eq!(written(press(&settings, 0, "Theme", Input::Choose(1))), [r#"theme="liquid-glass""#, r#"palette="neutral""#]);
        assert_eq!(written(press(&settings, 0, "Theme", Input::Choose(0))), [r#"theme="system""#]);
        assert_eq!(
            written(press(&settings, 1, "Fine-tune", Input::Slide(50.0))),
            [r#"sizeMode="fixed""#, r#"sizePreset="Large""#, "fineTune=50.0", "scale=60.0"]
        );
        assert_eq!(written(press(&settings, 3, "OpenAI Codex", Input::Toggle)), [r#"hiddenProviders=["x~y"]"#]);
        assert_eq!(written(press(&settings, 7, "Show history", Input::Choose(2))), [r#"historyMode="panel""#]);
        assert!(press(&settings, 0, "Theme", Input::Slide(1.0)).is_empty());
    }

    #[test]
    fn values_this_window_does_not_offer_stay_visible() {
        let settings = object(FULL).with("theme", "someday");
        let current = |section, label: &str| {
            let field = fields(section, &Object::new(), &settings, &[]).into_iter().find(|field| field.label == label);
            match field.unwrap().control {
                Control::Choice { current, .. } => current,
                _ => String::new(),
            }
        };
        assert_eq!(current(0, "Theme"), "someday (shown as System)");
        assert_eq!((current(1, "Position"), current(1, "Size")), ("Free".into(), "3/4 of the screen".into()));
    }

    #[test]
    fn a_test_notification_changes_no_setting() {
        for settings in ["{}", r#"{"notifications":{"enabled":true}}"#] {
            assert!(press(&object(settings), 6, "Send test notification", Input::Toggle).is_empty());
        }
    }
}
