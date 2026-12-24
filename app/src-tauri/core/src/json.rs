//! JSON values with the semantics the stored files rely on: ordered objects, exact integers,
//! `NaN` literals, and output that is byte-identical to the reference collector.
use std::fmt::Write;

/// Escaped lone surrogates decode to this noncharacter, so callers can reject text that has no UTF-8 form.
pub const LONE_SURROGATE: char = '\u{FDD0}';
const MAX_DEPTH: usize = 500;

#[derive(Clone, Debug, Default)]
pub enum Value {
    #[default]
    Null,
    Bool(bool),
    Int(i128),
    /// Integer digits beyond `i128`, kept verbatim.
    Big(String),
    Float(f64),
    Str(String),
    Array(Vec<Value>),
    Object(Object),
}

pub static NULL: Value = Value::Null;

#[derive(Clone, Debug, Default)]
pub struct Object(Vec<(String, Value)>);

impl Object {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        self.0.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    /// A missing key reads as null.
    pub fn field(&self, key: &str) -> &Value {
        self.get(key).unwrap_or(&NULL)
    }
    /// The first key that is present, even when its value is null.
    pub fn either(&self, keys: &[&str]) -> &Value {
        keys.iter().find_map(|key| self.get(key)).unwrap_or(&NULL)
    }
    pub fn text(&self, key: &str) -> Option<&str> {
        self.field(key).as_str()
    }
    pub fn contains(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
    pub fn set(&mut self, key: &str, value: impl Into<Value>) {
        let value = value.into();
        match self.get_mut(key) {
            Some(slot) => *slot = value,
            None => self.0.push((key.to_owned(), value)),
        }
    }
    pub fn remove(&mut self, key: &str) -> Option<Value> {
        let index = self.0.iter().position(|(k, _)| k == key)?;
        Some(self.0.remove(index).1)
    }
    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.set(key, value);
        self
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (&str, &Value)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v))
    }
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&str, &mut Value)> {
        self.0.iter_mut().map(|(k, v)| (k.as_str(), v))
    }
    pub fn values(&self) -> impl Iterator<Item = &Value> {
        self.0.iter().map(|(_, v)| v)
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl FromIterator<(String, Value)> for Object {
    /// Keys must already be unique.
    fn from_iter<T: IntoIterator<Item = (String, Value)>>(iter: T) -> Self {
        Self(iter.into_iter().collect())
    }
}

impl PartialEq for Object {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && (self.0 == other.0 || self.0.iter().all(|(k, v)| other.get(k) == Some(v)))
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        use Value::*;
        match (self, other) {
            (Null, Null) => true,
            (Str(a), Str(b)) | (Big(a), Big(b)) => a == b,
            (Array(a), Array(b)) => a == b,
            (Object(a), Object(b)) => a == b,
            (Bool(_) | Int(_), Bool(_) | Int(_)) => self.integer() == other.integer(),
            (Bool(_) | Int(_) | Float(_), Bool(_) | Int(_) | Float(_)) => self.float() == other.float(),
            _ => false,
        }
    }
}

impl Value {
    fn integer(&self) -> Option<i128> {
        match self {
            Value::Bool(b) => Some(i128::from(*b)),
            Value::Int(i) => Some(*i),
            _ => None,
        }
    }
    fn float(&self) -> f64 {
        match self {
            Value::Float(f) => *f,
            other => other.integer().map_or(f64::NAN, |i| i as f64),
        }
    }
    pub fn as_object(&self) -> Option<&Object> {
        if let Value::Object(o) = self { Some(o) } else { None }
    }
    pub fn as_object_mut(&mut self) -> Option<&mut Object> {
        if let Value::Object(o) = self { Some(o) } else { None }
    }
    pub fn as_array(&self) -> Option<&[Value]> {
        if let Value::Array(a) = self { Some(a) } else { None }
    }
    pub fn as_str(&self) -> Option<&str> {
        if let Value::Str(s) = self { Some(s) } else { None }
    }
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }
    pub fn is_true(&self) -> bool {
        matches!(self, Value::Bool(true))
    }
    /// Null for a missing key or for a value that is not an object.
    pub fn field(&self, key: &str) -> &Value {
        self.as_object().map_or(&NULL, |o| o.field(key))
    }
    /// The string value of a key, when it is a string.
    pub fn text(&self, key: &str) -> Option<&str> {
        self.field(key).as_str()
    }
    /// The object rows of a list; anything else reads as no rows.
    pub fn objects(&self) -> impl DoubleEndedIterator<Item = &Object> {
        self.as_array().unwrap_or_default().iter().filter_map(Value::as_object)
    }
}

macro_rules! from {
    ($($t:ty => |$v:ident| $e:expr;)*) => { $(impl From<$t> for Value { fn from($v: $t) -> Self { $e } })* };
}
from! {
    bool => |v| Value::Bool(v);
    i32 => |v| Value::Int(v.into());
    i64 => |v| Value::Int(v.into());
    u64 => |v| Value::Int(v.into());
    i128 => |v| Value::Int(v);
    usize => |v| Value::Int(v as i128);
    f64 => |v| Value::Float(v);
    &str => |v| Value::Str(v.to_owned());
    String => |v| Value::Str(v);
    &String => |v| Value::Str(v.clone());
    Object => |v| Value::Object(v);
    &Value => |v| v.clone();
}
impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(v: Option<T>) -> Self {
        v.map_or(Value::Null, Into::into)
    }
}
impl<T: Into<Value>> From<Vec<T>> for Value {
    fn from(v: Vec<T>) -> Self {
        Value::Array(v.into_iter().map(Into::into).collect())
    }
}

/// Ordered object literal: `obj! { "id" => id, "used" => 1.0 }`.
#[macro_export]
macro_rules! obj {
    ($($key:expr => $value:expr),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut object = $crate::json::Object::new();
        $(object.set($key, $value);)*
        object
    }};
}

#[derive(Debug)]
pub struct Invalid;

pub fn parse_bytes(bytes: &[u8]) -> Result<Value, Invalid> {
    parse(std::str::from_utf8(bytes).map_err(|_| Invalid)?)
}

pub fn parse(text: &str) -> Result<Value, Invalid> {
    let mut parser = Parser { text, bytes: text.as_bytes(), pos: 0 };
    parser.space();
    let value = parser.value(0)?;
    parser.space();
    if parser.pos == text.len() { Ok(value) } else { Err(Invalid) }
}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }
    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }
    fn eat(&mut self, byte: u8) -> bool {
        let hit = self.peek() == Some(byte);
        self.pos += usize::from(hit);
        hit
    }
    fn literal(&mut self, word: &str, value: Value) -> Result<Value, Invalid> {
        if !self.bytes[self.pos..].starts_with(word.as_bytes()) {
            return Err(Invalid);
        }
        self.pos += word.len();
        Ok(value)
    }
    fn value(&mut self, depth: usize) -> Result<Value, Invalid> {
        if depth > MAX_DEPTH {
            return Err(Invalid);
        }
        match self.peek().ok_or(Invalid)? {
            b'{' => self.object(depth),
            b'[' => self.array(depth),
            b'"' => self.string().map(Value::Str),
            b't' => self.literal("true", Value::Bool(true)),
            b'f' => self.literal("false", Value::Bool(false)),
            b'n' => self.literal("null", Value::Null),
            b'N' => self.literal("NaN", Value::Float(f64::NAN)),
            b'I' => self.literal("Infinity", Value::Float(f64::INFINITY)),
            b'-' if self.bytes.get(self.pos + 1) == Some(&b'I') => self.literal("-Infinity", Value::Float(f64::NEG_INFINITY)),
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err(Invalid),
        }
    }
    fn array(&mut self, depth: usize) -> Result<Value, Invalid> {
        self.pos += 1;
        let mut items = Vec::new();
        self.space();
        if self.eat(b']') {
            return Ok(Value::Array(items));
        }
        loop {
            self.space();
            items.push(self.value(depth + 1)?);
            self.space();
            if self.eat(b']') {
                return Ok(Value::Array(items));
            }
            if !self.eat(b',') {
                return Err(Invalid);
            }
        }
    }
    fn object(&mut self, depth: usize) -> Result<Value, Invalid> {
        self.pos += 1;
        let mut object = Object::new();
        // Large objects switch to an index so repeated-key checks stay linear overall.
        let mut index = std::collections::HashMap::new();
        self.space();
        if self.eat(b'}') {
            return Ok(Value::Object(object));
        }
        loop {
            self.space();
            if self.peek() != Some(b'"') {
                return Err(Invalid);
            }
            let key = self.string()?;
            self.space();
            if !self.eat(b':') {
                return Err(Invalid);
            }
            self.space();
            let value = self.value(depth + 1)?;
            if object.len() < 32 {
                object.set(&key, value);
            } else {
                if index.is_empty() {
                    index = object.0.iter().enumerate().map(|(i, (k, _))| (k.clone(), i)).collect();
                }
                match index.get(&key) {
                    Some(&i) => object.0[i].1 = value,
                    None => {
                        index.insert(key.clone(), object.len());
                        object.0.push((key, value));
                    }
                }
            }
            self.space();
            if self.eat(b'}') {
                return Ok(Value::Object(object));
            }
            if !self.eat(b',') {
                return Err(Invalid);
            }
        }
    }
    fn digits(&mut self) -> usize {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        self.pos - start
    }
    fn number(&mut self) -> Result<Value, Invalid> {
        let start = self.pos;
        self.eat(b'-');
        if !self.eat(b'0') && self.digits() == 0 {
            return Err(Invalid);
        }
        let mut end = self.pos;
        let mut float = false;
        if self.eat(b'.') && self.digits() > 0 {
            float = true;
            end = self.pos;
        }
        self.pos = end;
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if !self.eat(b'+') {
                self.eat(b'-');
            }
            if self.digits() > 0 {
                float = true;
                end = self.pos;
            }
        }
        self.pos = end;
        let raw = &self.text[start..end];
        if float {
            return raw.parse().map(Value::Float).map_err(|_| Invalid);
        }
        Ok(raw.parse().map_or_else(|_| Value::Big(raw.to_owned()), Value::Int))
    }
    fn hex(&mut self) -> Result<u32, Invalid> {
        let raw = self.bytes.get(self.pos..self.pos + 4).ok_or(Invalid)?;
        let mut value = 0;
        for byte in raw {
            value = value * 16 + (*byte as char).to_digit(16).ok_or(Invalid)?;
        }
        self.pos += 4;
        Ok(value)
    }
    fn escape(&mut self) -> Result<char, Invalid> {
        let byte = self.peek().ok_or(Invalid)?;
        self.pos += 1;
        Ok(match byte {
            b'"' | b'\\' | b'/' => byte as char,
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let high = self.hex()?;
                if (0xD800..0xDC00).contains(&high) && self.bytes[self.pos..].starts_with(b"\\u") {
                    let back = self.pos;
                    self.pos += 2;
                    let low = self.hex()?;
                    if (0xDC00..0xE000).contains(&low) {
                        return char::from_u32(0x10000 + ((high - 0xD800) << 10) + low - 0xDC00).ok_or(Invalid);
                    }
                    self.pos = back;
                }
                char::from_u32(high).unwrap_or(LONE_SURROGATE)
            }
            _ => return Err(Invalid),
        })
    }
    fn string(&mut self) -> Result<String, Invalid> {
        self.pos += 1;
        let mut out = String::new();
        loop {
            let start = self.pos;
            while !matches!(self.peek(), None | Some(b'"' | b'\\' | 0..=0x1f)) {
                self.pos += 1;
            }
            out.push_str(&self.text[start..self.pos]);
            match self.peek() {
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.pos += 1;
                    out.push(self.escape()?);
                }
                _ => return Err(Invalid),
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Style {
    pub ascii: bool,
    pub compact: bool,
    pub indent: bool,
}

/// `json.dumps(value)`: one line, ASCII escapes.
pub fn dumps(value: &Value) -> String {
    render(value, Style { ascii: true, ..Style::default() })
}
/// One line with raw Unicode.
pub fn line(value: &Value) -> String {
    render(value, Style::default())
}
/// One line, no spaces after separators.
pub fn compact(value: &Value, ascii: bool) -> String {
    render(value, Style { ascii, compact: true, indent: false })
}
/// Two-space indentation with raw Unicode, the format of every stored document.
pub fn pretty(value: &Value) -> String {
    render(value, Style { ascii: false, compact: false, indent: true })
}

pub fn render(value: &Value, style: Style) -> String {
    let mut out = String::new();
    write_value(&mut out, value, style, 0);
    out
}

fn write_items<T>(
    out: &mut String,
    (open, close): (char, char),
    items: impl ExactSizeIterator<Item = T>,
    style: Style,
    level: usize,
    mut each: impl FnMut(&mut String, T),
) {
    out.push(open);
    let empty = items.len() == 0;
    for (index, item) in items.enumerate() {
        if index > 0 {
            out.push_str(if style.compact || style.indent { "," } else { ", " });
        }
        if style.indent {
            out.push('\n');
            out.extend(std::iter::repeat_n("  ", level + 1));
        }
        each(out, item);
    }
    if style.indent && !empty {
        out.push('\n');
        out.extend(std::iter::repeat_n("  ", level));
    }
    out.push(close);
}

fn write_value(out: &mut String, value: &Value, style: Style, level: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(i) => {
            let _ = write!(out, "{i}");
        }
        Value::Big(digits) => out.push_str(digits),
        Value::Float(f) => out.push_str(&float_text(*f, ("NaN", "Infinity"))),
        Value::Str(s) => write_string(out, s, style.ascii),
        Value::Array(items) => write_items(out, ('[', ']'), items.iter(), style, level, |out, item| {
            write_value(out, item, style, level + 1);
        }),
        Value::Object(o) => write_items(out, ('{', '}'), o.0.iter(), style, level, |out, (key, item)| {
            write_string(out, key, style.ascii);
            out.push_str(if style.compact { ":" } else { ": " });
            write_value(out, item, style, level + 1);
        }),
    }
}

fn write_string(out: &mut String, text: &str, ascii: bool) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            // Still a lone surrogate for the reader; which one it was is not kept.
            LONE_SURROGATE if ascii => out.push_str("\\ud800"),
            c if (c as u32) < 0x20 || (ascii && !(' '..='~').contains(&c)) => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Shortest round-trip decimal text: `1.0`, `1e-05`, `1e+16`.
pub fn float_text(value: f64, (nan, infinity): (&str, &str)) -> String {
    if value.is_nan() {
        return nan.to_owned();
    }
    let sign = if value.is_sign_negative() { "-" } else { "" };
    if value.is_infinite() {
        return format!("{sign}{infinity}");
    }
    let scientific = format!("{:e}", value.abs());
    let (mantissa, exponent) = scientific.split_once('e').expect("scientific format");
    let exponent: i32 = exponent.parse().expect("decimal exponent");
    if (-4..16).contains(&exponent) {
        return format!("{value:?}");
    }
    let exponent_sign = if exponent < 0 { '-' } else { '+' };
    format!("{sign}{mantissa}e{exponent_sign}{:02}", exponent.abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_order_numbers_and_escapes() {
        let text = r#"{"b": 1, "a": [1.0, 1e-05, 1e+16, NaN, -Infinity], "s": "\u00e9\ud83d\ude00", "b": 2}"#;
        let value = parse(text).unwrap();
        assert_eq!(dumps(&value), r#"{"b": 2, "a": [1.0, 1e-05, 1e+16, NaN, -Infinity], "s": "\u00e9\ud83d\ude00"}"#);
        assert_eq!(
            parse("123456789012345678901234567890123456789012").map(|v| dumps(&v)).unwrap(),
            "123456789012345678901234567890123456789012"
        );
    }

    #[test]
    fn rejects_what_the_reference_rejects() {
        for text in ["", "01", "1.", "[1,]", "{\"a\":1,}", "\"\t\"", "{a:1}", "\u{feff}{}", "1 2", "+1", "\"\\u12\""] {
            assert!(parse(text).is_err(), "{text:?}");
        }
        assert!(parse(&"[".repeat(100_000)).is_err());
    }

    #[test]
    fn marks_lone_surrogates() {
        assert_eq!(parse(r#""\ud800x""#).unwrap().as_str().unwrap(), format!("{LONE_SURROGATE}x"));
    }

    #[test]
    fn deduplicates_keys_in_large_objects() {
        let text = format!("{{{}, \"k5\": -1}}", (0..100).map(|i| format!("\"k{i}\": {i}")).collect::<Vec<_>>().join(","));
        let value = parse(&text).unwrap();
        assert_eq!(value.as_object().unwrap().len(), 100);
        assert_eq!(value.field("k5"), &Value::Int(-1));
    }

    #[test]
    fn numbers_compare_across_types() {
        assert_eq!(parse("[1, true]").unwrap(), parse("[1.0, 1]").unwrap());
        assert_eq!(parse(r#"{"a":1,"b":2}"#).unwrap(), parse(r#"{"b":2,"a":1}"#).unwrap());
    }
}
