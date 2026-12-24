//! Provider registry. Detection never opens credentials.
use crate::json::Object;

mod claude;
mod codex;
mod common;
mod copilot;
mod costs;
mod gemini;
mod jetbrains;
mod keyed;

pub use claude::MAX_OBSERVATION_AGE;
pub use codex::executable as codex_executable;
pub use common::estimate_expired_windows;
pub use gemini::{
    agy, read_snapshot as read_gemini_snapshot, refresh as refresh_gemini, snapshot_path as gemini_snapshot_path,
    windows_from_usage as gemini_windows, write_snapshot as write_gemini_snapshot,
};

pub struct Meta {
    pub id: &'static str,
    pub label: &'static str,
    pub category: &'static str,
    pub auth: &'static str,
    pub experimental: bool,
    /// What the provider reads and connects to, shown before it is enabled.
    pub disclosure: &'static str,
    detect: fn() -> bool,
    read: fn(&Meta, Option<&Object>) -> Object,
}

impl Meta {
    pub fn detect(&self) -> bool {
        (self.detect)()
    }
    /// Read the quota; `previous` supplies a stale fallback.
    pub fn read(&self, previous: Option<&Object>) -> Object {
        (self.read)(self, previous)
    }
}

pub fn find(id: &str) -> Option<&'static Meta> {
    PROVIDERS.iter().find(|meta| meta.id == id)
}

/// Providers whose key can be stored with the `key` command.
pub const KEYED: [&str; 7] = ["openrouter", "deepseek", "zai", "moonshot", "siliconflow", "openai_admin", "anthropic_admin"];

pub static PROVIDERS: [Meta; 12] = [
    Meta {
        id: "claude",
        label: "Claude Code",
        category: "subscription",
        auth: "local-file",
        experimental: false,
        disclosure: "Reads ~/.claude/.credentials.json, ~/.claude.json and local observations; connects to api.anthropic.com. Optional limit reset grants identify this request as Claude Code on an undocumented endpoint that may stop working.",
        detect: claude::detect,
        read: claude::read,
    },
    Meta {
        id: "codex",
        label: "OpenAI Codex",
        category: "subscription",
        auth: "cli-login",
        experimental: false,
        disclosure: "Runs codex app-server; the installed CLI manages credentials and OpenAI connections. Read Codex session logs is a separate permission to fill gaps in account history",
        detect: codex::detect,
        read: codex::read,
    },
    Meta {
        id: "gemini",
        label: "Google Gemini",
        category: "subscription",
        auth: "cli-login",
        experimental: false,
        disclosure: "Reads local gemini-kota.json; explicit refresh runs agy with its own credentials and Google connections",
        detect: gemini::detect,
        read: gemini::read,
    },
    Meta {
        id: "copilot",
        label: "GitHub Copilot",
        category: "credits",
        auth: "cli-login",
        experimental: true,
        disclosure: "Runs gh auth token --hostname github.com and connects to api.github.com",
        detect: copilot::detect,
        read: copilot::read,
    },
    Meta {
        id: "openrouter",
        label: "OpenRouter",
        category: "api-balance",
        auth: "api-key",
        experimental: false,
        disclosure: "Reads OPENROUTER_API_KEY or local secrets.json; connects to openrouter.ai",
        detect: || common::detect_api_key("OPENROUTER_API_KEY"),
        read: keyed::openrouter,
    },
    Meta {
        id: "deepseek",
        label: "DeepSeek API",
        category: "api-balance",
        auth: "api-key",
        experimental: false,
        disclosure: "Reads DEEPSEEK_API_KEY or local secrets.json; connects to api.deepseek.com",
        detect: || common::detect_api_key("DEEPSEEK_API_KEY"),
        read: keyed::deepseek,
    },
    Meta {
        id: "jetbrains",
        label: "JetBrains AI",
        category: "credits",
        auth: "local-file",
        experimental: false,
        disclosure: "Reads JetBrains quota XML under the platform config directory; no network",
        detect: jetbrains::detect,
        read: jetbrains::read,
    },
    Meta {
        id: "zai",
        label: "Z.ai GLM Coding Plan",
        category: "subscription",
        auth: "api-key",
        experimental: true,
        disclosure: "Reads ZAI_API_KEY or local secrets.json; connects to api.z.ai",
        detect: || common::detect_api_key("ZAI_API_KEY"),
        read: keyed::zai,
    },
    Meta {
        id: "moonshot",
        label: "Moonshot / Kimi",
        category: "api-balance",
        auth: "api-key",
        experimental: true,
        disclosure: "Reads MOONSHOT_API_KEY or local secrets.json; connects to api.moonshot.ai",
        detect: || common::detect_api_key("MOONSHOT_API_KEY"),
        read: keyed::moonshot,
    },
    Meta {
        id: "siliconflow",
        label: "SiliconFlow",
        category: "api-balance",
        auth: "api-key",
        experimental: true,
        disclosure: "Reads SILICONFLOW_API_KEY or local secrets.json; connects to api.siliconflow.cn",
        detect: || common::detect_api_key("SILICONFLOW_API_KEY"),
        read: keyed::siliconflow,
    },
    Meta {
        id: "openai_admin",
        label: "OpenAI API spend",
        category: "api-balance",
        auth: "api-key",
        experimental: true,
        disclosure: "Reads OPENAI_ADMIN_KEY or local secrets.json; connects to api.openai.com",
        detect: || common::detect_api_key("OPENAI_ADMIN_KEY"),
        read: costs::openai,
    },
    Meta {
        id: "anthropic_admin",
        label: "Anthropic API spend",
        category: "api-balance",
        auth: "api-key",
        experimental: true,
        disclosure: "Reads ANTHROPIC_ADMIN_KEY or local secrets.json; connects to api.anthropic.com",
        detect: || common::detect_api_key("ANTHROPIC_ADMIN_KEY"),
        read: costs::anthropic,
    },
];
