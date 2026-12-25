//! The quote of the day, as `quote.js` shows it.

use std::io;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use quotacore::json::{Object, Value};
use quotacore::quote::daily_quote;
use quotacore::time::{Day, Stamp};
use slint::SharedString;

use crate::desktop::open_page;
use crate::{QuoteCard, Widget, WidgetShape, shape};

const RETRY: Duration = Duration::from_secs(240);

type Collect = fn(&str) -> io::Result<Object>;

/// Quotes come from the collector, which contacts Wikiquote once a day at most and keeps the answer.
pub struct Quotes {
    collect: Collect,
    /// The day and mode of what was asked for last.
    asked: Option<(Day, String)>,
    pending: Option<Receiver<Option<Object>>>,
    retry_at: Option<Instant>,
    data: Object,
    index: usize,
    is_stepped: bool,
}

impl Default for Quotes {
    fn default() -> Self {
        Self {
            collect: daily_quote,
            asked: None,
            pending: None,
            retry_at: None,
            data: Object::new(),
            index: 0,
            is_stepped: false,
        }
    }
}

pub fn is_shown(settings: &Object) -> bool {
    !matches!(shape::of(settings), WidgetShape::Pill | WidgetShape::Strip) && settings.field("quoteEnabled").is_true()
}

impl Quotes {
    /// Asks for the quotes of a new day or mode. Nothing is asked while quotes are off.
    pub fn ask(&mut self, settings: &Object, now: Stamp) {
        if !is_shown(settings) {
            (self.asked, self.retry_at, self.data) = (None, None, Object::new());
            return;
        }
        let mode = settings.text("quoteMode").unwrap_or("qotd").to_owned();
        let wanted = Some((now.local().unwrap_or(now).day(), mode.clone()));
        let is_known = wanted == self.asked && self.retry_at.is_none_or(|at| Instant::now() < at);
        if is_known || self.pending.is_some() {
            return;
        }
        self.asked = wanted;
        self.retry_at = None;
        let (answer, pending) = channel();
        self.pending = Some(pending);
        let collect = self.collect;
        std::thread::spawn(move || {
            let quotes = collect(&mode).inspect_err(|error| eprintln!("ai-usage-native: no quote: {error}"));
            // Fails only when the widget is closing.
            let _ = answer.send(quotes.ok());
        });
    }

    pub fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// True when an answer arrived or another card was chosen.
    pub fn take_change(&mut self) -> bool {
        let answer = match self.pending.as_ref().map(Receiver::try_recv) {
            None | Some(Err(TryRecvError::Empty)) => return std::mem::take(&mut self.is_stepped),
            Some(Ok(answer)) => answer,
            Some(Err(TryRecvError::Disconnected)) => None,
        };
        self.pending = None;
        self.retry_at = answer.is_none().then(|| Instant::now() + RETRY);
        self.data = answer.unwrap_or_else(|| Object::new().with("status", "offline"));
        true
    }

    fn cards(&self) -> &[Value] {
        self.data.field("cards").as_array().unwrap_or_default()
    }

    fn current(&self) -> Option<&Object> {
        let cards = self.cards();
        cards.get(self.index % cards.len().max(1))?.as_object()
    }

    pub fn step(&mut self, delta: i32) {
        let count = self.cards().len().max(1) as i64;
        self.index = (self.index as i64 % count + i64::from(delta)).rem_euclid(count) as usize;
        self.is_stepped = true;
    }

    pub fn card(&self, settings: &Object) -> QuoteCard {
        let is_offline = self.data.text("status") == Some("offline");
        let card = self.current();
        let part = |key: &str| card.and_then(|card| card.text(key)).filter(|text| !text.is_empty());
        let joined = |parts: [Option<&str>; 4]| parts.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let waiting = if is_offline { "Quotes unavailable · offline" } else { "Loading quote…" };
        QuoteCard {
            text: part("quote").unwrap_or(waiting).into(),
            author: joined([part("author").or(Some("Wikiquote")), part("work"), None, None]).into(),
            reason: format!("{}{}", if is_offline { "Offline · " } else { "" }, part("reason").unwrap_or_default()).into(),
            details: joined(["author", "work", "author_description", "reason"].map(part)).into(),
            has_link: self.link().is_some(),
            has_others: self.cards().len() > 1 && settings.field("quoteNavigation") != &Value::Bool(false),
        }
    }

    /// A remote value never becomes any other link.
    fn link(&self) -> Option<&str> {
        self.current()?.text("source_url").filter(|url| url.starts_with("https://en.wikiquote.org/wiki/"))
    }

    pub fn open_link(&self) {
        if let Some(url) = self.link() {
            open_page(url.to_owned());
        }
    }
}

/// The text, the smallest size and the shape that the quote was fitted to.
pub type Fitted = (SharedString, f32, WidgetShape);

/// The largest size at which the whole quote fits, or the smallest legible one.
pub fn fit(widget: &Widget, smallest: f32, last: &mut Fitted) {
    let wanted = (widget.get_quote().text, smallest, widget.get_shape());
    if *last == wanted {
        return;
    }
    *last = wanted;
    let largest: f32 = match widget.get_shape() {
        WidgetShape::Square => 11.0,
        WidgetShape::Circle => 12.0,
        _ => 18.0,
    };
    let mut size = largest.max(smallest);
    widget.set_quote_size(size);
    while widget.get_is_quote_too_long() && size > smallest {
        size = (size - 0.5).max(smallest);
        widget.set_quote_size(size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quotacore::json::parse;
    use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
    use slint::platform::{Platform, PlatformError, WindowAdapter};

    fn answer(_: &str) -> io::Result<Object> {
        let text = r#"{"status":"ok","cards":[
            {"quote":"One","author":"A","work":"W","reason":"R","source_url":"https://en.wikiquote.org/wiki/A"},
            {"quote":"Two","author":"B","reason":"","source_url":"https://en.wikiquote.org.example/wiki/B"}]}"#;
        Ok(parse(text).unwrap().as_object().unwrap().clone())
    }

    fn wait(quotes: &mut Quotes) {
        while !quotes.take_change() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn asks_only_when_wanted_and_once_a_day() {
        let now = Stamp::parse("2026-11-03T12:00:00+00:00").unwrap();
        let mut quotes = Quotes { collect: answer, ..Quotes::default() };
        quotes.ask(&Object::new(), now);
        assert!(!quotes.is_pending());
        let settings = Object::new().with("quoteEnabled", true);
        quotes.ask(&settings, now);
        assert_eq!(quotes.card(&settings).text, "Loading quote…");
        wait(&mut quotes);
        quotes.ask(&settings, now);
        assert!(!quotes.is_pending());
        quotes.ask(&settings.clone().with("quoteMode", "born"), now);
        assert!(quotes.is_pending());
        wait(&mut quotes);

        let card = quotes.card(&settings);
        assert_eq!((card.text.as_str(), card.author.as_str(), card.details.as_str()), ("One", "A · W", "A · W · R"));
        assert!(card.has_link && card.has_others);
        quotes.step(-1);
        let card = quotes.card(&settings.with("quoteNavigation", false));
        assert_eq!((card.text.as_str(), card.has_link, card.has_others), ("Two", false, false));
        quotes.step(1);
        assert_eq!(quotes.card(&Object::new()).text, "One");
    }

    struct Screen(std::rc::Rc<MinimalSoftwareWindow>);

    impl Platform for Screen {
        fn create_window_adapter(&self) -> Result<std::rc::Rc<dyn WindowAdapter>, PlatformError> {
            Ok(self.0.clone())
        }
    }

    #[test]
    fn a_new_shape_fits_the_quote_again() {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        window.set_size(slint::PhysicalSize::new(340, 700));
        slint::platform::set_platform(Box::new(Screen(window))).unwrap();
        let widget = Widget::new().unwrap();
        widget.set_has_quote(true);
        widget.set_quote(QuoteCard { text: "One".into(), ..QuoteCard::default() });
        let mut last = Fitted::default();
        let mut size = |shape| {
            widget.set_shape(shape);
            fit(&widget, 11.0, &mut last);
            widget.get_quote_size()
        };
        assert_eq!(size(WidgetShape::Portrait), 18.0);
        assert_eq!(size(WidgetShape::Square), 11.0);
        assert_eq!(size(WidgetShape::Portrait), 18.0);
    }

    #[test]
    fn a_failure_is_shown_and_asked_again_later() {
        let now = Stamp::parse("2026-11-03T12:00:00+00:00").unwrap();
        let settings = Object::new().with("quoteEnabled", true);
        let mut quotes = Quotes { collect: |_| Err(io::ErrorKind::PermissionDenied.into()), ..Quotes::default() };
        quotes.ask(&settings, now);
        wait(&mut quotes);
        assert_eq!(quotes.card(&settings).text, "Quotes unavailable · offline");
        quotes.ask(&settings, now);
        assert!(!quotes.is_pending());
        quotes.retry_at = Some(Instant::now());
        quotes.ask(&settings, now);
        assert!(quotes.is_pending());
    }
}
