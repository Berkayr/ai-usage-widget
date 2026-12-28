//! The settings window. A change is written at once; the widget follows the file.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::error::Error;
use std::rc::Rc;
use std::thread::JoinHandle;

use quotacore::json::Object;
use quotacore::paths::desktop_settings_path;
use slint::{ComponentHandle, ModelRc, VecModel};
use smithay_client_toolkit::compositor::CompositorState;
use smithay_client_toolkit::shell::xdg::window::Window;
use smithay_client_toolkit::shm::slot::SlotPool;

use crate::canvas::{Canvas, Role};
use crate::desktop::Desktop;
use crate::look::{Look, Surface};
use crate::settings::{self, Control, Field, Input, SECTIONS};
use crate::surface::{Newest, show};
use crate::{SettingsRow, SettingsWindow as View, Theme};

const SIZE: (u32, u32) = (640, 520);

enum Press {
    Field(usize, Input),
    Section,
    Undo,
}

pub struct SettingsWindow {
    pub canvas: Canvas,
    view: View,
    look: Surface,
    presses: Rc<RefCell<Vec<Press>>>,
    /// The settings when the window opened, and the keys that changed since.
    opened: Object,
    changed: BTreeSet<&'static str>,
    monitors: Vec<String>,
    /// Sends the test notification; true once the desktop took it.
    test: Option<JoinHandle<bool>>,
}

impl SettingsWindow {
    pub fn new(window: Window, settings: &Object, newest: &Newest) -> Result<Self, Box<dyn Error>> {
        window.set_title("AI Usage · Settings");
        window.set_app_id("ai-usage");
        let view = View::new()?;
        let slint_window = show(&view, newest)?;
        view.set_sections(ModelRc::new(VecModel::from_iter(SECTIONS.map(Into::into))));
        let presses = Rc::new(RefCell::new(Vec::new()));
        let press = {
            let presses = presses.clone();
            move |press: Press| presses.borrow_mut().push(press)
        };
        view.on_toggled({
            let press = press.clone();
            move |row| press(Press::Field(row as usize, Input::Toggle))
        });
        view.on_chosen({
            let press = press.clone();
            move |row, option| press(Press::Field(row as usize, Input::Choose(option as usize)))
        });
        view.on_slid({
            let press = press.clone();
            move |row, value| press(Press::Field(row as usize, Input::Slide(value)))
        });
        view.on_section_chosen({
            let press = press.clone();
            move || press(Press::Section)
        });
        view.on_undo(move || press(Press::Undo));
        let mut canvas = Canvas::new(Role::Window(window), None, slint_window);
        canvas.request(SIZE, 1.0);
        Ok(Self {
            canvas,
            view,
            look: Surface::default(),
            presses,
            opened: settings.clone(),
            changed: BTreeSet::new(),
            monitors: Vec::new(),
            test: None,
        })
    }

    pub fn update(&mut self, snapshot: &Object, settings: &Object, desktop: &Desktop, monitors: Vec<String>) {
        self.monitors = monitors;
        let look = Look::solid(settings, desktop);
        look.apply(&self.view.global::<Theme>());
        // The desktop draws the frame.
        self.look = Surface { radius: 0.0, line: look.surface.fill, ..look.surface };
        let rows = settings::fields(self.view.get_section() as usize, snapshot, settings, &self.monitors).into_iter().map(row);
        self.view.set_rows(ModelRc::new(VecModel::from_iter(rows)));
        self.view.set_can_undo(!self.changed.is_empty());
        self.canvas.window.request_redraw();
    }

    /// Writes what the user changed. True when the rows are out of date.
    pub fn answer(&mut self, snapshot: &Object, settings: &Object) -> bool {
        let presses = self.presses.take();
        let is_pressed = !presses.is_empty();
        for press in presses {
            let result = match press {
                Press::Section => continue,
                Press::Undo => {
                    let result = settings::restore(&desktop_settings_path(), &self.opened, &self.changed);
                    if result.is_ok() {
                        self.changed.clear();
                    }
                    result
                }
                Press::Field(row, input) => {
                    let field = settings::fields(self.view.get_section() as usize, snapshot, settings, &self.monitors)
                        .into_iter()
                        .nth(row);
                    if field.as_ref().is_some_and(|field| matches!(field.control, Control::SendTest)) {
                        self.send_test();
                        continue;
                    }
                    let edits = field.map(|field| field.edits(input)).unwrap_or_default();
                    let keys: Vec<_> = edits.iter().map(|(key, _)| *key).collect();
                    let result = settings::save(&desktop_settings_path(), edits);
                    if result.is_ok() {
                        self.changed.extend(keys);
                    }
                    result
                }
            };
            let note = result.err().map(|error| format!("settings.json was not changed: {error}")).unwrap_or_default();
            self.view.set_note(note.into());
        }
        is_pressed
    }

    fn send_test(&mut self) {
        if self.test.is_none() {
            let arguments = ["notify", "--test", "--desktop-only"].map(String::from);
            // The desktop can take seconds to answer.
            self.test = Some(std::thread::spawn(move || quotacore::cli::embed(&arguments, Vec::new()).0 == 0));
            self.view.set_note("Sending desktop test…".into());
        }
    }

    pub fn is_testing(&self) -> bool {
        self.test.is_some()
    }

    /// Shows how a finished test ended.
    pub fn follow_test(&mut self) {
        let Some(test) = self.test.take_if(|test| test.is_finished()) else { return };
        let is_sent = test.join().unwrap_or(false);
        let failure = "Test notification failed. Check your desktop notification service.";
        self.view.set_note(if is_sent { "Desktop test sent." } else { failure }.into());
    }

    pub fn draw(&self, pool: &mut SlotPool, compositor: &CompositorState) -> Result<(), Box<dyn Error>> {
        self.canvas.draw(pool, compositor, &self.look)
    }
}

fn row(field: Field) -> SettingsRow {
    let row = SettingsRow { label: field.label.into(), ..SettingsRow::default() };
    match field.control {
        Control::Note => SettingsRow { kind: 3, ..row },
        Control::SendTest => SettingsRow { kind: 4, value: "Send".into(), ..row },
        Control::Toggle(is_on, _) => SettingsRow { is_on, ..row },
        Control::Choice { current, options } => SettingsRow {
            kind: 1,
            value: current.into(),
            options: ModelRc::new(VecModel::from_iter(options.into_iter().map(|(name, _)| name.into()))),
            ..row
        },
        Control::Number { value, range, unit, .. } => SettingsRow {
            kind: 2,
            number: value as f32,
            minimum: *range.start() as f32,
            maximum: *range.end() as f32,
            unit: unit.into(),
            ..row
        },
    }
}
