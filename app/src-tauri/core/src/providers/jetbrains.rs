//! JetBrains AI credits from the IDE's quota file, without changing IDE state.
use super::Meta;
use super::common::failed_record;
use crate::json::{self, Object, Value};
use crate::local_history::{modified, open_regular};
use crate::paths::{env, user_home};
use crate::schema::{Meter, Record, timestamp, unavailable};
use crate::time::Stamp;
use crate::value::{number, truthy};
use std::io::{ErrorKind, Read};
use std::path::PathBuf;

/// The IDE stores hundred-thousandths of a credit.
const SCALE: f64 = 100_000.0;

fn quota_files() -> Vec<PathBuf> {
    let config = env("XDG_CONFIG_HOME").map(PathBuf::from).filter(|path| path.is_absolute());
    let base = config.unwrap_or_else(|| user_home().join(".config")).join("JetBrains");
    let products = std::fs::read_dir(base).into_iter().flatten().flatten();
    products
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .map(|entry| entry.path().join("options/AIAssistantQuotaManager2.xml"))
        .collect()
}

pub fn detect() -> bool {
    quota_files().iter().any(|path| path.is_file())
}

fn amounts(quota: &Value) -> Option<(f64, f64)> {
    number(quota.field("current")).zip(number(quota.field("maximum")))
}

fn parse(text: &str) -> Option<Vec<Object>> {
    // The byte order mark is not part of the document.
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let document = roxmltree::Document::parse_with_options(text.trim_start_matches('\u{feff}'), options).ok()?;
    let option = |name| {
        let named = document.descendants().rfind(|node| node.attribute("name") == Some(name));
        named.and_then(|node| node.attribute("value")).filter(|value| !value.is_empty())
    };
    let quota = json::parse(option("quotaInfo")?).ok()?;
    quota.as_object()?;
    if !matches!(quota.field("type"), Value::Null) && quota.text("type") != Some("Available") {
        return None;
    }
    let (used, limit) = amounts(quota.field("tariffQuota")).or_else(|| amounts(&quota))?;
    if used < 0.0 || limit <= 0.0 {
        return None;
    }
    let refill = option("nextRefill").and_then(|refill| json::parse(refill).ok());
    let left = if limit > used { limit - used } else { 0.0 };
    let mut meters = vec![
        Meter {
            used: (used / SCALE).into(),
            limit: (limit / SCALE).into(),
            remaining: (left / SCALE).into(),
            resets_at: refill.and_then(|refill| timestamp(refill.field("next"))),
        }
        .build("monthly-credits", "Monthly AI credits", "credits"),
    ];
    if let Some(top_up) = number(quota.field("topUpQuota").field("available")).filter(|value| *value >= 0.0) {
        let meter = Meter { remaining: (top_up / SCALE).into(), ..Meter::default() };
        meters.push(meter.build("top-up-credits", "Top-up credits", "credits"));
    }
    Some(meters)
}

pub fn read(meta: &Meta, previous: Option<&Object>) -> Object {
    let failed = |state: &str, error: &str| failed_record(meta, previous, state, error, None);
    let mut files: Vec<(f64, PathBuf)> = quota_files()
        .into_iter()
        .filter_map(|path| path.metadata().ok().filter(|info| info.is_file()).map(|info| (modified(&info), path)))
        .collect();
    files.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, path) in files {
        let opened = open_regular(&path).and_then(|mut file| {
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            Ok((bytes, modified(&file.metadata()?)))
        });
        let (bytes, stamp) = match opened {
            Ok(result) => result,
            // The IDE replaced or removed the file; use the next newest one.
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(_) => return failed("SOURCE_UNAVAILABLE", "JetBrains quota file unavailable"),
        };
        let Some(meters) = std::str::from_utf8(&bytes).ok().and_then(parse) else {
            return failed("SCHEMA_CHANGED", "JetBrains quota file has an unsupported format");
        };
        let captured_at = Stamp::from_epoch(stamp).map(Stamp::iso);
        return Record { state: "OK", source: Some("local-file"), captured_at, meters, ..Record::default() }.build(meta);
    }
    if previous.is_some_and(|previous| truthy(previous.field("meters"))) {
        return failed("SOURCE_UNAVAILABLE", "JetBrains quota file not found");
    }
    unavailable(meta, "NOT_INSTALLED", "JetBrains quota file not found".to_owned())
}
