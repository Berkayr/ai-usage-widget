//! The first start: which providers to track, as `providers.js` asks it in the web widget.

use quotacore::config;
use quotacore::json::{Object, Value};
use quotacore::providers::PROVIDERS;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::look::Look;
use crate::{Choice, Widget, logo, model};

/// The room of the list, in cards.
pub const ROOM: usize = 3;

/// What `providers.js` calls each provider, and how to set up those that need a command line tool.
const TEXTS: [(&str, &str, &str); 12] = [
    ("claude", "Claude Code", "Set up Claude Code (claude) and sign in to create your local credentials."),
    ("codex", "Codex", "Install Codex CLI (codex) and sign in."),
    ("gemini", "Antigravity (Gemini)", "Install Antigravity CLI (agy), sign in and refresh."),
    ("copilot", "GitHub Copilot", "Install GitHub CLI (gh) and sign in."),
    ("openrouter", "OpenRouter", ""),
    ("deepseek", "DeepSeek", ""),
    ("jetbrains", "JetBrains AI", ""),
    ("zai", "Z.ai GLM Coding Plan", ""),
    ("moonshot", "Moonshot / Kimi", ""),
    ("siliconflow", "SiliconFlow", ""),
    ("openai_admin", "OpenAI API spend", ""),
    ("anthropic_admin", "Anthropic API spend", ""),
];

/// Saves the choice and asks for the first data. The changed file closes the list.
pub fn connect(widget: &Widget) {
    let weak = widget.as_weak();
    widget.on_save_choices(move || {
        let Some(widget) = weak.upgrade() else { return };
        let chosen: Vec<_> = widget.get_choices().iter().filter(|choice| choice.is_on).map(|choice| choice.id).collect();
        match config::choose(&chosen) {
            Ok(()) => widget.invoke_refresh(),
            Err(error) => widget.set_consent_note(format!("Unable to save provider choices: {error}").into()),
        }
    });
}

fn choices(look: &Look) -> Vec<Choice> {
    let choice = |meta: &quotacore::providers::Meta| {
        let is_detected = meta.detect();
        let (_, name, setup) = TEXTS.iter().find(|(id, ..)| *id == meta.id)?;
        let logo = model::NAMES.iter().find(|(id, ..)| *id == meta.id).map(|(_, _, svg)| logo::shapes(svg, look.text()));
        Some(Choice {
            id: meta.id.into(),
            name: if is_detected { format!("{name} (detected)").into() } else { (*name).into() },
            logo: logo.unwrap_or_default(),
            description: meta.disclosure.into(),
            setup: if is_detected { "".into() } else { (*setup).into() },
            is_on: false,
        })
    };
    PROVIDERS.iter().filter_map(choice).collect()
}

/// Until the user has chosen, the list takes the place of the cards, in the shape that has room for it.
pub fn limit(settings: &mut Object, snapshot: &mut Object) -> bool {
    // A damaged file is not a first start.
    let is_open = config::load().is_ok_and(|config| !config.initialized);
    if is_open {
        *snapshot = Object::new();
        settings.set("shape", "portrait");
        // Without this, compact-strip stays a strip.
        settings.set("stripLayoutVersion", 1);
        settings.set("sizeMode", "fixed");
        for key in ["quoteEnabled", "showExtraWindows", "historyEnabled"] {
            settings.set(key, Value::Bool(false));
        }
    }
    is_open
}

/// Keeps what is already checked in an open list.
pub fn show(widget: &Widget, is_open: bool, look: &Look) {
    if is_open != (widget.get_choices().row_count() > 0) {
        let choices = if is_open { choices(look) } else { Vec::new() };
        widget.set_choices(ModelRc::new(VecModel::from(choices)));
        widget.set_consent_note("".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_provider_has_a_text() {
        assert_eq!(PROVIDERS.each_ref().map(|meta| meta.id), TEXTS.map(|(id, ..)| id));
    }
}
