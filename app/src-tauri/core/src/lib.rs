//! Quota collection for AI coding tools: the native port of the `quotacore` Python package.
#![deny(unsafe_code)]

pub mod console;
pub mod http;
pub mod json;
pub mod paths;
pub mod privacy;
pub mod process;
pub mod time;
pub mod value;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
