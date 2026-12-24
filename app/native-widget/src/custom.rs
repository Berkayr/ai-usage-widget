//! Settings that are more than one switch or list: colors, alert levels, quiet hours and reset credits.

use std::collections::BTreeSet;

use quotacore::json::{Object, Value};
use quotacore::limit_meters::{is_reset_credits, read_limit_meters};
use quotacore::value::plain_number;
use slint::Color;

use crate::blocks::name;
use crate::desktop::Desktop;
use crate::look::{Look, hex, parse_color};
use crate::settings::{Control, Edit, Field, read};

fn choice(label: String, current: String, options: Vec<(String, Vec<Edit>)>) -> Field {
    Field { label, control: Control::Choice { current, options } }
}

/// The accent and the background: from the palette, or mixed by hand.
pub fn colors(settings: &Object) -> Vec<Field> {
    let (accent, background) = Look::solid(settings, &Desktop::default()).main_colors();
    let mut fields = color("Accent", "accent", accent, settings);
    fields.extend(color("Background", "background", background, settings));
    fields
}

fn color(label: &str, key: &'static str, shown: Color, settings: &Object) -> Vec<Field> {
    let own = settings.text(key).and_then(|text| parse_color(text, shown));
    let current = own.map_or_else(|| "From palette".into(), |own| format!("Custom {}", hex(own)));
    let options = vec![("From palette".into(), vec![(key, Value::Null)]), ("Custom".into(), vec![(key, hex(shown).into())])];
    let mut fields = vec![choice(format!("{label} color"), current, options)];
    let Some(own) = own else { return fields };
    let hsva = own.to_hsva();
    let parts = [hsva.hue, hsva.saturation * 100.0, hsva.value * 100.0];
    for (index, (name, most, unit)) in
        [("hue", 359, "°"), ("saturation", 100, "%"), ("brightness", 100, "%")].into_iter().enumerate()
    {
        let write = Box::new(move |value: i32| {
            let mut parts = parts;
            parts[index] = value as f32;
            let [hue, saturation, brightness] = parts;
            vec![(key, hex(Color::from_hsva(hue, saturation / 100.0, brightness / 100.0, 1.0)).into())]
        });
        let control = Control::Number { value: parts[index].into(), range: 0..=most, unit, write };
        fields.push(Field { label: format!("{label} {name}"), control });
    }
    fields
}

/// Percentages that can each be turned on or off.
pub fn alert_levels(settings: &Object) -> Field {
    const OFFERED: [i64; 8] = [50, 60, 70, 75, 80, 90, 95, 100];
    let chosen: BTreeSet<i64> = match read(settings, "notifications.thresholds").as_array() {
        Some(levels) => levels.iter().filter_map(plain_number).map(|level| level as i64).collect(),
        None => BTreeSet::from([70, 90, 100]),
    };
    let levels: BTreeSet<i64> = chosen.iter().copied().chain(OFFERED).collect();
    let options = levels.into_iter().map(|level| {
        let is_chosen = chosen.contains(&level);
        let mut next = chosen.clone();
        if !next.remove(&level) {
            next.insert(level);
        }
        let next: Vec<Value> = next.into_iter().map(Value::from).collect();
        let label = if is_chosen { format!("✓ {level}%") } else { format!("{level}%") };
        (label, vec![("notifications.thresholds", next.into())])
    });
    let texts: Vec<String> = chosen.iter().map(|level| format!("{level}%")).collect();
    let current = if texts.is_empty() { "None".into() } else { texts.join(", ") };
    choice("Alert at".into(), current, options.collect())
}

/// The hours without notifications, which may cross midnight.
pub fn quiet_hours(settings: &Object) -> Vec<Field> {
    const START: &str = "notifications.quiet_start";
    const END: &str = "notifications.quiet_end";
    let hours = || (0..24).map(|hour| format!("{hour:02}:00"));
    let (start, end) = (read(settings, START).as_str(), read(settings, END).as_str());
    let mut starts = vec![("Off".to_owned(), vec![(START, Value::Null), (END, Value::Null)])];
    starts.extend(hours().map(|hour| {
        let end = end.unwrap_or("07:00");
        (hour.clone(), vec![(START, hour.as_str().into()), (END, end.into())])
    }));
    // One time without the other has no effect.
    let (Some(start), Some(end)) = (start, end) else {
        return vec![choice("Quiet hours from".into(), "Off".into(), starts)];
    };
    let ends = hours().map(|hour| (hour.clone(), vec![(END, hour.as_str().into())])).collect();
    vec![choice("Quiet hours from".into(), start.into(), starts), choice("Quiet hours until".into(), end.into(), ends)]
}

/// Where the reset credits of a provider appear, for providers that have some.
pub fn reset_credits(snapshot: &Object, settings: &Object) -> Vec<Field> {
    const KEYS: [(&str, &str); 3] = [
        ("claude", "limitVisibility.claude/reset-credits"),
        ("codex", "limitVisibility.codex/reset-credits"),
        ("gemini", "limitVisibility.gemini/reset-credits"),
    ];
    let has_credits = |provider: &&Object| read_limit_meters(provider).into_iter().any(|row| is_reset_credits(&row.into()));
    let fields = snapshot.field("providers").objects().filter(has_credits).filter_map(|provider| {
        let (_, key) = KEYS.into_iter().find(|(id, _)| provider.text("id") == Some(id))?;
        let current = match read(settings, key) {
            Value::Bool(true) => "Show",
            Value::Bool(false) => "Hide",
            _ => "Automatic",
        };
        let options = [("Automatic", Value::Null), ("Show", true.into()), ("Hide", false.into())];
        let options = options.into_iter().map(|(label, value)| (label.to_owned(), vec![(key, value)])).collect();
        Some(choice(format!("{} · Reset credits", name(provider)), current.into(), options))
    });
    fields.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use quotacore::json::{line, parse};

    fn object(text: &str) -> Object {
        parse(text).unwrap().as_object().unwrap().clone()
    }

    fn options(field: Field) -> (String, Vec<(String, String)>) {
        let Control::Choice { current, options } = field.control else { panic!("not a list") };
        let texts = |edits: Vec<Edit>| edits.into_iter().map(|(_, value)| line(&value)).collect::<Vec<_>>().join(" ");
        (current, options.into_iter().map(|(label, edits)| (label, texts(edits))).collect())
    }

    #[test]
    fn a_level_is_added_or_taken_away() {
        let (current, choices) = options(alert_levels(&Object::new()));
        assert_eq!(current, "70%, 90%, 100%");
        assert!(
            choices.contains(&("✓ 90%".into(), "[70, 100]".into()))
                && choices.contains(&("80%".into(), "[70, 80, 90, 100]".into()))
        );
        let (current, choices) = options(alert_levels(&object(r#"{"notifications":{"thresholds":[42]}}"#)));
        assert_eq!((current.as_str(), choices[0].clone()), ("42%", ("✓ 42%".into(), "[]".into())));
    }

    #[test]
    fn quiet_hours_need_both_times() {
        let fields = quiet_hours(&object(r#"{"notifications":{"quiet_start":"22:30"}}"#));
        assert_eq!(fields.len(), 1);
        let (current, choices) = options(fields.into_iter().next().unwrap());
        assert_eq!((current.as_str(), choices[23].1.as_str()), ("Off", r#""22:00" "07:00""#));
        let fields = quiet_hours(&object(r#"{"notifications":{"quiet_start":"22:30","quiet_end":"06:15"}}"#));
        let texts: Vec<_> = fields.into_iter().map(options).collect();
        assert_eq!((texts[0].0.as_str(), texts[1].0.as_str()), ("22:30", "06:15"));
        assert_eq!((texts[0].1[0].1.as_str(), texts[0].1[1].1.as_str()), ("null null", r#""00:00" "06:15""#));
    }

    #[test]
    fn a_custom_color_can_be_mixed() {
        assert_eq!(colors(&Object::new()).len(), 2);
        let fields = colors(&object(r##"{"accent":"#ff0000"}"##));
        assert_eq!(fields.len(), 5);
        let Control::Number { write, .. } = &fields[1].control else { panic!("not a number") };
        assert_eq!(line(&write(120)[0].1), r##""#00ff00""##);
    }
}
