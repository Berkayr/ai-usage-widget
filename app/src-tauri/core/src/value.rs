//! Lenient conversions for provider data: percentages arrive as numbers, numeric text or junk.
use crate::json::{LONE_SURROGATE, Value, float_text};

/// Minutes between the first and last representable date.
pub const MAX_WINDOW_MINUTES: i128 = 5_258_964_959;

/// A finite float from a number or numeric text; booleans are not measurements.
pub fn number(value: &Value) -> Option<f64> {
    let result = match value {
        Value::Int(i) => *i as f64,
        Value::Big(digits) => digits.parse().ok()?,
        Value::Float(f) => *f,
        Value::Str(s) => parse_float(s)?,
        _ => return None,
    };
    result.is_finite().then_some(result)
}

/// Like [`number`], but only for JSON numbers.
pub fn plain_number(value: &Value) -> Option<f64> {
    if is_number(value) { number(value) } else { None }
}

pub fn is_number(value: &Value) -> bool {
    matches!(value, Value::Int(_) | Value::Big(_) | Value::Float(_))
}

pub fn uint64(value: &Value) -> Option<u64> {
    if let Value::Int(i) = value { u64::try_from(*i).ok() } else { None }
}

/// A non-negative integer that every JSON reader can represent exactly.
pub fn small_count(value: &Value) -> Option<i128> {
    if let Value::Int(i) = value { (0..1 << 53).contains(i).then_some(*i) } else { None }
}

/// Underscores may separate digits in numeric text.
fn plain_digits(text: &str) -> Option<String> {
    let text = strip(text);
    let bytes = text.as_bytes();
    for (i, byte) in bytes.iter().enumerate() {
        let digit = |j: Option<usize>| j.and_then(|j| bytes.get(j)).is_some_and(u8::is_ascii_digit);
        if *byte == b'_' && !(digit(i.checked_sub(1)) && digit(Some(i + 1))) {
            return None;
        }
    }
    Some(text.replace('_', ""))
}

fn parse_float(text: &str) -> Option<f64> {
    plain_digits(text)?.parse().ok()
}

/// Truncate a number or parse integer text.
pub fn integer(value: &Value) -> Option<i128> {
    match value {
        Value::Bool(b) => Some(i128::from(*b)),
        Value::Int(i) => Some(*i),
        Value::Float(f) if f.is_finite() && f.abs() < 1e38 => Some(f.trunc() as i128),
        Value::Str(s) => plain_digits(s)?.parse().ok(),
        _ => None,
    }
}

pub fn quota_minutes(value: &Value) -> Option<i128> {
    if matches!(value, Value::Bool(_)) {
        return None;
    }
    integer(value).filter(|minutes| (0..=MAX_WINDOW_MINUTES).contains(minutes))
}

pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Int(i) => *i != 0,
        Value::Big(_) => true,
        Value::Float(f) => *f != 0.0,
        Value::Str(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// The first value that is not empty, zero, false or null.
pub fn first_truthy<'a>(values: impl IntoIterator<Item = &'a Value>) -> Option<&'a Value> {
    values.into_iter().find(|v| truthy(v))
}

/// Display text of any value, as identifiers and labels are stored.
pub fn text(value: &Value) -> String {
    match value {
        Value::Str(s) => s.clone(),
        other => literal(other),
    }
}

fn literal(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        Value::Int(i) => i.to_string(),
        Value::Big(digits) => digits.clone(),
        Value::Float(f) => float_text(*f, ("nan", "inf")),
        Value::Str(s) => {
            let quote = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
            let mut out = String::from(quote);
            for c in s.chars() {
                match c {
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    '\\' => out.push_str("\\\\"),
                    c if c == quote => out.extend(['\\', c]),
                    c => out.push(c),
                }
            }
            out.push(quote);
            out
        }
        Value::Array(a) => format!("[{}]", a.iter().map(literal).collect::<Vec<_>>().join(", ")),
        Value::Object(o) => {
            let items: Vec<_> = o.iter().map(|(k, v)| format!("{}: {}", literal(&Value::from(k)), literal(v))).collect();
            format!("{{{}}}", items.join(", "))
        }
    }
}

pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

pub fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// Trimmed text, when any is left.
pub fn nonblank(value: &Value) -> Option<&str> {
    value.as_str().map(strip).filter(|s| !s.is_empty())
}

/// Collapse whitespace runs and trim.
pub fn squeeze(text: &str) -> String {
    text.split(is_space).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

pub fn title_case(text: &str) -> String {
    let mut after_letter = false;
    let mut out = String::new();
    for c in text.chars() {
        if after_letter {
            out.extend(c.to_lowercase());
        } else {
            out.extend(c.to_uppercase());
        }
        after_letter = c.is_lowercase() || c.is_uppercase();
    }
    out
}

/// Whether text decoded from JSON can be written back as UTF-8.
pub fn is_encodable(text: &str) -> bool {
    !text.contains(LONE_SURROGATE)
}

/// Whether the snapshot can hold this value and the desktop reader can load it again.
pub fn is_writable(value: &Value) -> bool {
    match value {
        Value::Float(f) => f.is_finite(),
        Value::Big(_) => number(value).is_some(),
        Value::Str(s) => is_encodable(s),
        Value::Array(a) => a.iter().all(is_writable),
        Value::Object(o) => o.iter().all(|(k, v)| is_encodable(k) && is_writable(v)),
        _ => true,
    }
}

/// Whether every string in the value has a UTF-8 form.
pub fn has_valid_text(value: &Value) -> bool {
    match value {
        Value::Str(s) => is_encodable(s),
        Value::Array(a) => a.iter().all(has_valid_text),
        Value::Object(o) => o.iter().all(|(k, v)| is_encodable(k) && has_valid_text(v)),
        _ => true,
    }
}

/// Collapse control characters and whitespace runs into single spaces.
pub fn single_line(value: &Value) -> String {
    let break_at = |c: char| is_space(c) || c < ' ' || ('\u{7f}'..='\u{9f}').contains(&c);
    let text = value.as_str().unwrap_or_default();
    text.split(break_at).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

pub fn slugify(text: &str, fallback: &str) -> String {
    let mut out = String::new();
    for c in strip(text).to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let slug = out.trim_end_matches('-');
    if slug.is_empty() { fallback.to_owned() } else { slug.to_owned() }
}

/// Decimal rounding of the exact binary value, ties to even.
pub fn round_to(value: f64, digits: usize) -> f64 {
    format!("{value:.digits$}").parse().unwrap_or(value)
}

/// Six significant digits without trailing zeros (`%g`).
pub fn general(value: f64) -> String {
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.into();
    }
    let scientific = format!("{value:.5e}");
    let (mantissa, exponent) = scientific.split_once('e').expect("scientific format");
    let exponent: i32 = exponent.parse().expect("decimal exponent");
    let trim = |s: &str| {
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_owned() } else { s.to_owned() }
    };
    if (-4..6).contains(&exponent) {
        return trim(&format!("{value:.*}", (5 - exponent) as usize));
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{}e{sign}{:02}", trim(mantissa), exponent.abs())
}

/// Correctly rounded mean; plain summation can differ from the stored value in the last digit.
pub fn mean(values: &[f64]) -> f64 {
    let (mut sum, mut error) = (0.0f64, 0.0f64);
    for &value in values {
        let next = sum + value;
        let shadow = next - sum;
        error += (sum - (next - shadow)) + (value - shadow);
        sum = next;
    }
    let count = values.len() as f64;
    let quotient = (sum + error) / count;
    let remainder = f64::mul_add(-quotient, count, sum) + error;
    quotient + remainder / count
}

/// Thousands separators, as in token totals.
pub fn grouped(value: i128) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::from(if value < 0 { "-" } else { "" });
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_finite_measurements() {
        let read = |v: &str| number(&Value::from(v));
        assert_eq!(read(" 12.5 "), Some(12.5));
        assert_eq!(read("1_000"), Some(1000.0));
        for junk in ["", "nan", "inf", "1__0", "_1", "12%"] {
            assert_eq!(read(junk), None, "{junk}");
        }
        assert_eq!(number(&Value::Bool(true)), None);
        assert_eq!(number(&Value::Big("9".repeat(400))), None);
    }

    #[test]
    fn formats_like_the_reference() {
        for (value, text) in [(0.00001234, "1.234e-05"), (1234567.0, "1.23457e+06"), (12.0, "12"), (99.95, "99.95")] {
            assert_eq!(general(value), text);
        }
        assert_eq!(round_to(2.675, 2), 2.67);
        assert_eq!(round_to(0.125, 2), 0.12);
        assert_eq!(slugify(" Claude & GPT ", "x"), "claude-gpt");
        assert_eq!(slugify("--", "x"), "x");
        assert_eq!(title_case("opus 4b max"), "Opus 4B Max");
        assert_eq!(grouped(1234567), "1,234,567");
        assert_eq!(mean(&[0.1, 0.2, 0.3]), 0.2);
    }
}
