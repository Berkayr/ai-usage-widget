//! Turns the small part of wiki markup found in quotation pages into plain text.
use crate::json::LONE_SURROGATE;
use crate::value::squeeze;

/// The named character references that occur in prose.
const ENTITIES: [(&str, &str); 72] = [
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("apos", "'"),
    ("nbsp", "\u{a0}"),
    ("ensp", "\u{2002}"),
    ("emsp", "\u{2003}"),
    ("thinsp", "\u{2009}"),
    ("shy", "\u{ad}"),
    ("zwnj", "\u{200c}"),
    ("zwj", "\u{200d}"),
    ("ndash", "–"),
    ("mdash", "—"),
    ("horbar", "―"),
    ("lsquo", "‘"),
    ("rsquo", "’"),
    ("sbquo", "‚"),
    ("ldquo", "“"),
    ("rdquo", "”"),
    ("bdquo", "„"),
    ("laquo", "«"),
    ("raquo", "»"),
    ("lsaquo", "‹"),
    ("rsaquo", "›"),
    ("hellip", "…"),
    ("bull", "•"),
    ("middot", "·"),
    ("dagger", "†"),
    ("Dagger", "‡"),
    ("deg", "°"),
    ("sect", "§"),
    ("para", "¶"),
    ("copy", "©"),
    ("reg", "®"),
    ("trade", "™"),
    ("times", "×"),
    ("divide", "÷"),
    ("minus", "−"),
    ("plusmn", "±"),
    ("frac12", "½"),
    ("frac14", "¼"),
    ("frac34", "¾"),
    ("prime", "′"),
    ("Prime", "″"),
    ("iexcl", "¡"),
    ("iquest", "¿"),
    ("pound", "£"),
    ("euro", "€"),
    ("cent", "¢"),
    ("yen", "¥"),
    ("agrave", "à"),
    ("aacute", "á"),
    ("acirc", "â"),
    ("auml", "ä"),
    ("aring", "å"),
    ("aelig", "æ"),
    ("ccedil", "ç"),
    ("egrave", "è"),
    ("eacute", "é"),
    ("ecirc", "ê"),
    ("euml", "ë"),
    ("iacute", "í"),
    ("iuml", "ï"),
    ("ntilde", "ñ"),
    ("oacute", "ó"),
    ("ocirc", "ô"),
    ("ouml", "ö"),
    ("oslash", "ø"),
    ("uacute", "ú"),
    ("uuml", "ü"),
    ("szlig", "ß"),
];

fn is_word(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || c == '_')
}

/// Replace every match; `matcher` gets the text before and from each position and returns the
/// replacement with the matched length.
fn replace(text: &str, matcher: impl Fn(&str, &str) -> Option<(String, usize)>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(next) = text[at..].chars().next() {
        match matcher(&text[..at], &text[at..]) {
            Some((replacement, length)) if length > 0 => {
                out += &replacement;
                at += length;
            }
            _ => {
                out.push(next);
                at += next.len_utf8();
            }
        }
    }
    out
}

fn strip_prefix_ignoring_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &text[prefix.len()..])
}

fn numeric_reference(body: &str) -> Option<char> {
    let digits = body.strip_prefix('#')?;
    let code = match digits.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
        None => digits.parse().ok()?,
    };
    Some(char::from_u32(code).filter(|c| *c != '\0').unwrap_or(char::REPLACEMENT_CHARACTER))
}

fn unescape(text: &str) -> String {
    replace(text, |_, rest| {
        let body = &rest.strip_prefix('&')?[..rest.find(';').filter(|end| (2..=10).contains(end))? - 1];
        let named = || ENTITIES.iter().find(|(name, _)| *name == body).map(|(_, text)| (*text).to_owned());
        Some((numeric_reference(body).map(String::from).or_else(named)?, body.len() + 2))
    })
}

/// Length of a comment, or of a reference with its contents.
fn hidden_length(rest: &str) -> Option<usize> {
    if let Some(body) = rest.strip_prefix("<!--") {
        return body.find("-->").map(|end| end + 7);
    }
    let attributes = strip_prefix_ignoring_case(rest, "<ref").filter(|rest| !is_word(rest.chars().next()))?;
    let body = rest.len() - attributes.len() + attributes.find('>')? + 1;
    let end = rest[body..].to_ascii_lowercase().find("</ref>")?;
    Some(body + end + 6)
}

fn line_break(rest: &str) -> Option<usize> {
    let tail = strip_prefix_ignoring_case(rest, "<br")?.trim_start();
    let tail = tail.strip_prefix('/').unwrap_or(tail).strip_prefix('>')?;
    Some(rest.len() - tail.len())
}

/// `[[page|label]]`
fn wiki_link(rest: &str) -> Option<(String, usize)> {
    let body = rest.strip_prefix("[[")?;
    let end = body.find(']').filter(|end| *end > 0 && body[*end..].starts_with("]]"))?;
    let inner = &body[..end];
    let label = inner.split_once('|').map(|(_, label)| label).filter(|label| !label.is_empty());
    Some((label.unwrap_or(inner).to_owned(), end + 4))
}

/// `[https://address label]`
fn web_link(rest: &str) -> Option<(String, usize)> {
    let address = rest.strip_prefix("[http://").or_else(|| rest.strip_prefix("[https://"))?;
    let space = address.find(char::is_whitespace).filter(|space| *space > 0)?;
    let label = address[space..].trim_start();
    let end = label.find(']').filter(|end| *end > 0)?;
    Some((label[..end].to_owned(), rest.len() - label.len() + end + 1))
}

/// Split template arguments without splitting nested templates or wiki links.
fn template_parts(text: &str) -> Vec<&str> {
    let (mut parts, mut start, mut depth, mut links, mut at) = (Vec::new(), 0, 0, 0, 0);
    while at < text.len() {
        let rest = &text.as_bytes()[at..];
        let step = match rest {
            [b'{', b'{', ..] => (1, 0),
            [b'}', b'}', ..] => (-1, 0),
            [b'[', b'[', ..] => (0, 1),
            [b']', b']', ..] => (0, -1),
            _ => {
                if rest[0] == b'|' && depth == 0 && links == 0 {
                    parts.push(&text[start..at]);
                    start = at + 1;
                }
                at += 1;
                continue;
            }
        };
        depth += step.0;
        links += step.1;
        at += 2;
    }
    parts.push(&text[start..]);
    parts
}

/// The text of a quotation template; every other template is dropped.
fn template_text(body: &str) -> String {
    let parts = template_parts(body);
    if !matches!(parts[0].trim().to_lowercase().as_str(), "quote" | "quotation" | "cquote") {
        return String::new();
    }
    let named = |name: &str| {
        let pairs = parts[1..].iter().rev().filter_map(|part| part.split_once('='));
        pairs.into_iter().find(|(key, _)| key.trim().to_lowercase() == name).map(|(_, value)| value)
    };
    let positional = || parts[1..].iter().find(|part| !part.contains('=')).copied();
    named("quote").or_else(|| named("text")).or_else(|| named("1")).or_else(positional).unwrap_or_default().to_owned()
}

fn innermost_template(rest: &str) -> Option<(String, usize)> {
    let body = rest.strip_prefix("{{")?;
    let end = body.find(['{', '}']).filter(|end| body[*end..].starts_with("}}"))?;
    Some((template_text(&body[..end]), end + 4))
}

fn tag_or_emphasis(rest: &str) -> Option<usize> {
    if rest.starts_with('<') {
        return rest.find('>').map(|end| end + 1);
    }
    Some(rest.len() - rest.trim_start_matches('\'').len()).filter(|length| *length >= 2)
}

/// Layout sizes such as `12.5px`, which occasionally arrive as positional arguments.
fn layout_size(before: &str, rest: &str) -> Option<usize> {
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let whole = digits(rest);
    if whole == 0 || is_word(before.chars().next_back()) {
        return None;
    }
    let fraction = rest[whole..].strip_prefix('.').map(digits).filter(|length| *length > 0).map_or(0, |length| length + 1);
    let unit = &rest[whole + fraction..];
    let unit_length = ["px", "em", "rem", "pt"].into_iter().find_map(|name| {
        let tail = strip_prefix_ignoring_case(unit, name)?;
        (!is_word(tail.chars().next())).then_some(name.len())
    })?;
    Some(whole + fraction + unit_length)
}

fn delete(text: &str, length: impl Fn(&str, &str) -> Option<usize>) -> String {
    replace(text, |before, rest| Some((String::new(), length(before, rest)?)))
}

/// Plain text of a wiki fragment, at most 6000 characters.
pub fn clean(text: &str) -> String {
    let text = delete(&unescape(text), |_, rest| hidden_length(rest));
    let text = replace(&text, |_, rest| Some((" ".into(), line_break(rest)?)));
    let text = replace(&text, |_, rest| wiki_link(rest));
    let mut text = replace(&text, |_, rest| web_link(rest));
    loop {
        let next = replace(&text, |_, rest| innermost_template(rest));
        if next == text {
            break;
        }
        text = next;
    }
    let text = delete(&text, |_, rest| tag_or_emphasis(rest));
    let text = delete(&text, layout_size).replace(LONE_SURROGATE, "\u{fffd}");
    let text = replace(&squeeze(&text), |_, rest| {
        let mark = rest.strip_prefix(' ')?.chars().next()?;
        ",.;:!?%".contains(mark).then(|| (mark.into(), 2))
    });
    text.chars().take(6000).collect()
}

/// An author or work, without the separators around it.
pub fn clean_field(text: &str) -> String {
    squeeze(clean(text).trim_matches([' ', '~', '—', '–']))
}

/// A named argument of the page's outer template.
pub fn parameter<'a>(page: &'a str, name: &str) -> &'a str {
    let Some(start) = page.find("{{") else { return "" };
    let end = page.rfind("}}").unwrap_or(page.len()).max(start + 2);
    let arguments = template_parts(&page[start + 2..end]).into_iter().skip(1).filter_map(|part| part.split_once('='));
    arguments.into_iter().find(|(key, _)| key.trim().to_lowercase() == name).map_or("", |(_, value)| value)
}

pub fn without_comments(page: &str) -> String {
    delete(page, |_, rest| if rest.starts_with("<!--") { hidden_length(rest) } else { None }).trim().to_owned()
}

/// `Author in Work`, split at the first separate word "in".
pub fn split_work(text: &str) -> (&str, Option<&str>) {
    let is_space = |c: Option<char>| c.is_some_and(char::is_whitespace);
    for (at, _) in text.char_indices() {
        let Some(tail) = strip_prefix_ignoring_case(&text[at..], "in") else { continue };
        if is_space(text[..at].chars().next_back()) && is_space(tail.chars().next()) {
            return (text[..at].trim_end(), Some(tail.trim_start()));
        }
    }
    (text, None)
}

/// The target of the first wiki link.
pub fn first_link(text: &str) -> Option<&str> {
    text.match_indices("[[").find_map(|(at, _)| {
        let target = &text[at + 2..];
        let target = &target[..target.find([']', '|']).unwrap_or(target.len())];
        (!target.is_empty()).then_some(target)
    })
}

/// The year in `December 24, 1999` or `24 December 1999`.
pub fn year_of(text: &str, month: &str, day: &str) -> Option<String> {
    let after_date = |rest: &str| {
        let [first, second] = if rest.starts_with(|c: char| c.is_ascii_digit()) { [day, month] } else { [month, day] };
        let middle = strip_prefix_ignoring_case(rest, first)?;
        let tail = strip_prefix_ignoring_case(middle.strip_prefix(' ')?, second)?;
        if is_word(tail.chars().next()) {
            return None;
        }
        let year = tail.strip_prefix(',').unwrap_or(tail).strip_prefix(' ')?;
        let length = year.bytes().take_while(u8::is_ascii_digit).count();
        (length == 4 && !is_word(year[4..].chars().next())).then(|| year[..4].to_owned())
    };
    text.char_indices().filter(|(at, _)| !is_word(text[..*at].chars().next_back())).find_map(|(at, _)| after_date(&text[at..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_markup() {
        for (raw, expected) in [
            ("A &amp; B&nbsp;&mdash; ''c''", "A & B — c"),
            ("[[w:Page|Label]] and [[Page]]<ref name=\"x\">note</ref> !", "Label and Page!"),
            ("one<br />two <!-- hidden --> three", "one two three"),
            ("{{quote|Text {{small|x}} here|12px}}", "Text here"),
            ("[https://example.com/a the label] 12.5px wide", "the label wide"),
            ("{{unknown|{{quote|text=kept}}}}", ""),
        ] {
            assert_eq!(clean(raw), expected, "{raw}");
        }
    }

    #[test]
    fn reads_template_arguments() {
        let page = "{{Qotd | quote = A [[b|c]] {{d|e}} | author = [[Ada]] in ''Notes'' }}";
        assert_eq!(parameter(page, "quote").trim(), "A [[b|c]] {{d|e}}");
        assert_eq!(split_work(parameter(page, "author").trim()), ("[[Ada]]", Some("''Notes''")));
        assert_eq!(first_link("[[]] [[Ada#x|y]]"), Some("Ada#x"));
        assert_eq!(year_of("On 24 December 1999.", "December", "24").as_deref(), Some("1999"));
        assert_eq!(year_of("December 24, 19999", "December", "24"), None);
    }
}
