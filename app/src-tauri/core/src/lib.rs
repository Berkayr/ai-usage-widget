//! Quota collection for AI coding tools: the native port of the `quotacore` Python package.
#![deny(unsafe_code)]

pub mod bar;
pub mod cli;
pub mod codex_history;
pub mod collector;
pub mod commands;
pub mod config;
pub mod console;
pub mod desktop_notification;
pub mod display_privacy;
pub mod forecast;
pub mod hooks;
pub mod http;
pub mod json;
pub mod limit_meters;
pub mod local_history;
pub mod notification_delivery;
pub mod notifications;
pub mod options;
pub mod pace;
pub mod panel;
pub mod paths;
pub mod privacy;
pub mod process;
pub mod providers;
pub mod queue;
pub mod quota_history;
pub mod quote;
pub mod samples;
pub mod schema;
pub mod service_status;
pub mod session_bus;
pub mod statusline;
pub mod time;
pub mod value;
pub mod wikitext;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
