//! Which providers the user enabled, and their optional permissions.
use crate::json::{Object, Value};
use crate::obj;
use crate::paths::{atomic_json, config_dir, lock, read_object, read_store};
use crate::providers::PROVIDERS;
use crate::value::integer;
use std::io::{self, ErrorKind};

/// What `ProviderSettings` stores of each entry in the file.
const PROVIDER_FIELDS: [&str; 4] = ["enabled", "order", "local_history", "reset_grants"];

/// Providers with an opt-in local log history permission.
pub const HISTORY_PROVIDERS: [&str; 3] = ["claude", "codex", "gemini"];

#[derive(Clone, Debug)]
pub struct ProviderSettings {
    pub id: String,
    pub enabled: bool,
    pub order: i128,
    pub local_history: bool,
    pub reset_grants: bool,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub providers: Vec<ProviderSettings>,
    pub interval: i128,
    pub initialized: bool,
}

/// The existing provider configuration could not be loaded.
#[derive(Debug)]
pub struct Unreadable;

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Unable to read provider settings. Check config.json and its permissions.")
    }
}

impl Config {
    pub fn normalize(data: &Object) -> Self {
        let empty = Object::new();
        let source = data.field("providers").as_object().unwrap_or(&empty);
        let mut providers: Vec<ProviderSettings> = Vec::new();
        let known = PROVIDERS.iter().map(|meta| meta.id);
        let extra = source.iter().filter(|(id, item)| item.as_object().is_some() && !known.clone().any(|k| k == *id));
        for id in known.clone().chain(extra.map(|(id, _)| id)) {
            let item = source.field(id);
            providers.push(ProviderSettings {
                id: id.to_owned(),
                enabled: item.field("enabled").is_true(),
                order: integer(item.field("order")).unwrap_or(providers.len() as i128),
                local_history: HISTORY_PROVIDERS.contains(&id) && item.field("local_history").is_true(),
                reset_grants: id == "claude" && item.field("reset_grants").is_true(),
            });
        }
        Self {
            providers,
            interval: integer(data.field("interval")).unwrap_or(300).max(30),
            // Legacy files omitted initialized; explicit values must be boolean true.
            initialized: data.get("initialized").map_or(!source.is_empty(), Value::is_true),
        }
    }

    pub fn provider(&self, id: &str) -> Option<&ProviderSettings> {
        self.providers.iter().find(|item| item.id == id)
    }

    pub fn provider_mut(&mut self, id: &str) -> Option<&mut ProviderSettings> {
        self.providers.iter_mut().find(|item| item.id == id)
    }

    pub fn is_enabled(&self, id: &str) -> bool {
        self.initialized && self.provider(id).is_some_and(|item| item.enabled)
    }

    /// `explicit` also lists the permissions that are off.
    pub fn to_object(&self, explicit: bool) -> Object {
        let mut providers = Object::new();
        for item in &self.providers {
            let mut row = obj! { "enabled" => item.enabled, "order" => item.order };
            let has_history = HISTORY_PROVIDERS.contains(&item.id.as_str());
            if item.local_history {
                row.set("local_history", true);
            }
            if item.reset_grants {
                row.set("reset_grants", true);
            }
            if explicit && has_history {
                row.set("local_history", item.local_history);
            }
            if explicit && item.id == "claude" {
                row.set("reset_grants", item.reset_grants);
            }
            providers.set(&item.id, row);
        }
        obj! { "providers" => providers, "interval" => self.interval, "initialized" => self.initialized }
    }
}

/// Load the configuration, creating the disabled default on first use.
pub fn load() -> Result<Config, Unreadable> {
    let path = config_dir().join("config.json");
    let read = || read_object(&path).map(|data| Config::normalize(&data));
    let result = read().or_else(|error| {
        if error.kind() != ErrorKind::NotFound {
            return Err(error);
        }
        // A writer may initialize the file between the first read and the lock.
        let _lock = lock(&path)?;
        read().or_else(|error| {
            if error.kind() != ErrorKind::NotFound || path.is_symlink() {
                return Err(error);
            }
            let config = Config::normalize(&Object::new());
            atomic_json(&path, &config.to_object(false).into())?;
            Ok(config)
        })
    });
    result.map_err(|_| Unreadable)
}

pub fn load_or_default() -> Config {
    load().unwrap_or_else(|_| Config::normalize(&Object::new()))
}

/// Track these providers and no others.
pub fn choose(ids: &[impl AsRef<str>]) -> io::Result<()> {
    edit(|config| {
        for provider in &mut config.providers {
            provider.enabled = ids.iter().any(|id| id.as_ref() == provider.id);
        }
        config.initialized = true;
    })
}

pub fn edit(change: impl FnOnce(&mut Config)) -> io::Result<()> {
    let path = config_dir().join("config.json");
    let _lock = lock(&path)?;
    let saved = read_store(&path)?;
    let mut config = Config::normalize(&saved);
    change(&mut config);
    atomic_json(&path, &keep_unknown(&saved, config.to_object(false)).into())
}

/// Put back what only another version of the app reads.
fn keep_unknown(saved: &Object, mut config: Object) -> Object {
    let empty = Object::new();
    let Some(providers) = config.get_mut("providers").and_then(Value::as_object_mut) else { return config };
    for (id, item) in saved.field("providers").as_object().unwrap_or(&empty).iter() {
        match providers.get_mut(id).map(Value::as_object_mut) {
            None => providers.set(id, item.clone()),
            Some(Some(written)) => {
                for (key, value) in item.as_object().unwrap_or(&empty).iter() {
                    if !PROVIDER_FIELDS.contains(&key) {
                        written.set(key, value.clone());
                    }
                }
            }
            Some(None) => {}
        }
    }
    for (key, value) in saved.iter() {
        if !config.contains(key) {
            config.set(key, value.clone());
        }
    }
    config
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::{dumps, parse};

    #[test]
    fn saving_keeps_what_another_version_wrote() {
        let saved = r#"{"schema": 2, "initialized": true, "providers": {"claude": {"enabled": true, "order": 4, "team": "x",
            "local_history": "yes"}, "newer": {"enabled": true, "plan": [1]}, "later": "on"}}"#;
        let saved = parse(saved).unwrap().as_object().unwrap().clone();
        let mut config = Config::normalize(&saved);
        config.provider_mut("claude").unwrap().reset_grants = true;
        let written = keep_unknown(&saved, config.to_object(false));
        let providers = written.field("providers");
        assert_eq!(dumps(providers.field("claude")), r#"{"enabled": true, "order": 4, "reset_grants": true, "team": "x"}"#);
        assert_eq!(dumps(providers.field("newer")), r#"{"enabled": true, "order": 12, "plan": [1]}"#);
        assert_eq!(providers.field("later").as_str(), Some("on"));
        assert_eq!(dumps(written.field("schema")), "2");
    }
}
