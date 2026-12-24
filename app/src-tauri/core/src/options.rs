//! Command line options, with the conventions of the original command: `--name value`,
//! `--name=value`, unambiguous abbreviations and exit code 2 for mistakes.
use crate::providers::PROVIDERS;

#[derive(Clone, Copy)]
pub enum Takes {
    Nothing,
    Text,
    Number,
    /// A number, or this one when the option is given without a value.
    NumberOr(i64),
    Choice(&'static [&'static str]),
    Provider,
}

#[derive(Clone, Copy)]
pub struct Opt {
    pub name: &'static str,
    pub takes: Takes,
    /// Options with the same non-zero group exclude each other.
    pub group: u8,
    /// Internal options have no help text.
    pub help: &'static str,
}

pub const fn flag(name: &'static str, group: u8, help: &'static str) -> Opt {
    Opt { name, takes: Takes::Nothing, group, help }
}

pub const fn opt(name: &'static str, takes: Takes, help: &'static str) -> Opt {
    Opt { name, takes, group: 0, help }
}

#[derive(Debug, PartialEq)]
pub enum Stop {
    Help,
    Mistake(String),
}

pub fn mistake<T>(message: impl Into<String>) -> Result<T, Stop> {
    Err(Stop::Mistake(message.into()))
}

#[derive(Debug, Default)]
pub struct Args {
    options: Vec<(&'static str, String)>,
    pub words: Vec<String>,
}

impl Args {
    pub fn has(&self, name: &str) -> bool {
        self.text(name).is_some()
    }
    pub fn text(&self, name: &str) -> Option<&str> {
        self.options.iter().rev().find(|(known, _)| *known == name).map(|(_, value)| value.as_str())
    }
    pub fn number(&self, name: &str) -> Option<i64> {
        self.text(name)?.trim().parse().ok()
    }
    /// The only expected word.
    pub fn word(&self) -> &str {
        self.words.first().map_or("", String::as_str)
    }
}

fn quoted(names: impl IntoIterator<Item = &'static str>) -> String {
    names.into_iter().map(|name| format!("'{name}'")).collect::<Vec<_>>().join(", ")
}

pub fn check_choice(what: &str, value: &str, choices: &[&'static str]) -> Result<(), Stop> {
    if choices.contains(&value) {
        return Ok(());
    }
    mistake(format!("argument {what}: invalid choice: '{value}' (choose from {})", quoted(choices.iter().copied())))
}

pub fn check_provider(what: &str, value: &str) -> Result<(), Stop> {
    check_choice(what, value, &PROVIDERS.each_ref().map(|meta| meta.id))
}

fn find<'a>(options: &'a [Opt], name: &str) -> Result<&'a Opt, Stop> {
    if let Some(option) = options.iter().find(|option| option.name == name) {
        return Ok(option);
    }
    let candidates: Vec<&Opt> = options.iter().filter(|option| option.name.starts_with(name)).collect();
    match candidates.as_slice() {
        [option] => Ok(option),
        [] => mistake(format!("unrecognized arguments: {name}")),
        several => {
            let names: Vec<&str> = several.iter().map(|option| option.name).collect();
            mistake(format!("ambiguous option: {name} could match {}", names.join(", ")))
        }
    }
}

fn is_number(text: &str) -> bool {
    text.trim().parse::<i64>().is_ok()
}

/// Whether an argument can be the value of the option before it.
fn is_value(text: &str) -> bool {
    !text.starts_with('-') || text == "-" || is_number(text) || text.contains(' ')
}

fn take_value(
    option: &Opt,
    inline: Option<String>,
    rest: &mut std::iter::Peekable<std::slice::Iter<String>>,
) -> Result<String, Stop> {
    let name = option.name;
    if let Takes::Nothing = option.takes {
        return match inline {
            Some(value) => mistake(format!("argument {name}: ignored explicit argument '{value}'")),
            None => Ok(String::new()),
        };
    }
    let value = inline.or_else(|| rest.next_if(|next| is_value(next)).cloned());
    let value = match (value, option.takes) {
        (Some(value), _) => value,
        (None, Takes::NumberOr(default)) => default.to_string(),
        (None, _) => return mistake(format!("argument {name}: expected one argument")),
    };
    match option.takes {
        Takes::Number | Takes::NumberOr(_) if !is_number(&value) => {
            mistake(format!("argument {name}: invalid int value: '{value}'"))
        }
        Takes::Choice(choices) => check_choice(name, &value, choices).map(|()| value),
        Takes::Provider => check_provider(name, &value).map(|()| value),
        _ => Ok(value),
    }
}

/// Read options and words. With `keep_rest`, everything from the first word on is kept as given.
pub fn parse(options: &[Opt], arguments: &[String], keep_rest: bool) -> Result<Args, Stop> {
    let mut args = Args::default();
    let mut rest = arguments.iter().peekable();
    while let Some(argument) = rest.next() {
        let is_word = is_value(argument) || argument == "--";
        if is_word && keep_rest {
            args.words = [argument].into_iter().chain(rest).cloned().collect();
            return Ok(args);
        }
        if argument == "--" {
            args.words.extend(rest.cloned());
            return Ok(args);
        }
        if is_word {
            args.words.push(argument.clone());
            continue;
        }
        if argument == "-h" || argument == "--help" {
            return Err(Stop::Help);
        }
        let (name, inline) = match argument.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (argument.as_str(), None),
        };
        let option = if name.starts_with("--") { find(options, name)? } else { find(options, argument)? };
        let value = take_value(option, inline, &mut rest)?;
        let is_rival = |(other, _): &&(&str, String)| {
            *other != option.name && options.iter().any(|o| o.name == *other && o.group == option.group && o.group > 0)
        };
        if let Some((other, _)) = args.options.iter().find(is_rival) {
            return mistake(format!("argument {}: not allowed with argument {other}", option.name));
        }
        args.options.push((option.name, value));
    }
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPTIONS: [Opt; 5] = [
        flag("--line", 1, ""),
        flag("--json", 1, ""),
        opt("--watch", Takes::NumberOr(5), ""),
        opt("--width", Takes::Number, ""),
        opt("--mode", Takes::Choice(&["a", "b"]), ""),
    ];

    fn read(text: &str) -> Result<Args, Stop> {
        parse(&OPTIONS, &text.split(' ').map(str::to_owned).collect::<Vec<_>>(), false)
    }

    #[test]
    fn reads_values_and_abbreviations() {
        let args = read("--wat --wid=-7 --mode b word").unwrap();
        assert_eq!((args.number("--watch"), args.number("--width"), args.text("--mode")), (Some(5), Some(-7), Some("b")));
        assert_eq!(args.word(), "word");
        assert_eq!(read("--watch 9 --json").unwrap().number("--watch"), Some(9));
    }

    #[test]
    fn rejects_mistakes() {
        for text in ["--w 5", "--width", "--width x", "--mode c", "--line --json", "--line=1", "--other", "-x"] {
            assert!(matches!(read(text), Err(Stop::Mistake(_))), "{text}");
        }
        assert!(matches!(read("--line -h"), Err(Stop::Help)));
    }
}
