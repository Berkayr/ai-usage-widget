//! Bounded HTTPS requests without redirects, so credentials never follow a redirect to another host.
use crate::time::{Day, Stamp};
use std::io::Read;
use std::time::Duration;
use ureq::config::AutoHeaderValue;

pub const MAX_BYTES: u64 = 1024 * 1024;

pub enum Failure {
    /// The server answered with a status outside 2xx.
    Status {
        code: u16,
        retry_after: Option<String>,
    },
    TooLarge,
    Unavailable,
}

pub struct Options<'a> {
    pub headers: &'a [(&'a str, &'a str)],
    pub timeout: Duration,
    pub proxy: bool,
}

fn agent(options: &Options) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        // Requests carry only the headers a provider asks for.
        .accept(AutoHeaderValue::None)
        .user_agent(AutoHeaderValue::None)
        .timeout_global(Some(options.timeout));
    let config = if options.proxy { config } else { config.proxy(None) };
    config.build().into()
}

#[cfg(feature = "test-hooks")]
fn target(url: &str) -> String {
    match std::env::var("QUOTACORE_TEST_HTTP") {
        Ok(server) => url.replacen("https://", &format!("{server}/"), 1),
        Err(_) => url.to_owned(),
    }
}
#[cfg(not(feature = "test-hooks"))]
fn target(url: &str) -> &str {
    url
}

fn body(response: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Vec<u8>, Failure> {
    let mut response = response.map_err(|_| Failure::Unavailable)?;
    let code = response.status().as_u16();
    if !(200..300).contains(&code) {
        let retry_after = response.headers().get("retry-after").and_then(|v| v.to_str().ok()).map(str::to_owned);
        return Err(Failure::Status { code, retry_after });
    }
    let mut bytes = Vec::new();
    let reader = response.body_mut().with_config().limit(MAX_BYTES + 2).reader();
    reader.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|_| Failure::Unavailable)?;
    if bytes.len() as u64 > MAX_BYTES { Err(Failure::TooLarge) } else { Ok(bytes) }
}

pub fn get(url: &str, options: &Options) -> Result<Vec<u8>, Failure> {
    let mut request = agent(options).get(target(url));
    for (name, value) in options.headers {
        request = request.header(*name, *value);
    }
    body(request.call())
}

pub fn post(url: &str, payload: &[u8], options: &Options) -> Result<Vec<u8>, Failure> {
    let mut request = agent(options).post(target(url));
    for (name, value) in options.headers {
        request = request.header(*name, *value);
    }
    body(request.send(payload))
}

/// Seconds from a `Retry-After` header: a delay or an HTTP date.
pub fn retry_after_seconds(value: Option<&str>) -> Option<i64> {
    let value = value?;
    if !value.bytes().all(|b| (b' '..=b'~').contains(&b)) {
        return None;
    }
    let value = value.trim();
    if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
        return if value.len() <= 10 { value.parse().ok() } else { None };
    }
    let date = http_date(value)?;
    Some((date.since(Stamp::now()).ceil() as i64).max(0))
}

/// `Wed, 21 Oct 2026 07:28:00 GMT` and the obsolete dashed form. A date without a zone is ambiguous.
fn http_date(text: &str) -> Option<Stamp> {
    let text = text.split_once(',').map_or(text, |(_, rest)| rest);
    let parts: Vec<&str> = text.split([' ', '-']).filter(|part| !part.is_empty()).collect();
    let [day, month, year, clock, rest @ ..] = parts.as_slice() else { return None };
    let names = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let month = month.to_ascii_lowercase();
    let month = 1 + names.iter().position(|name| month.starts_with(name))? as i64;
    let year: i64 = year.parse().ok()?;
    let year = if year > 99 {
        year
    } else if year > 68 {
        year + 1900
    } else {
        year + 2000
    };
    let date = Day::from_civil(year, month, day.parse().ok()?)?;
    let [zone] = rest else { return None };
    let offset = match zone.to_ascii_uppercase().as_str() {
        "GMT" | "UTC" | "UT" | "Z" => "+0000".to_owned(),
        zone if zone.len() == 5 && zone.starts_with('+') => zone.to_owned(),
        // The separator above consumed the sign of a negative offset.
        zone if zone.len() == 4 && zone != "0000" => format!("-{zone}"),
        _ => return None,
    };
    let clock = clock.split(':').map(|part| format!("{part:0>2}")).collect::<Vec<_>>().join(":");
    Stamp::parse(&format!("{}T{clock}{offset}", date.iso()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_http_dates() {
        for text in [
            "Wed, 21 Oct 2026 07:28:00 GMT",
            "Wednesday, 21-Oct-26 07:28:00 GMT",
            "21 Oct 2026 08:28:00 +0100",
            "21 Oct 2026 06:28:00 -0100",
        ] {
            assert_eq!(http_date(text).map(Stamp::iso).unwrap().get(..4), Some("2026"), "{text}");
            assert_eq!(http_date(text), Stamp::parse("2026-10-21T07:28:00Z"), "{text}");
        }
        for text in ["soon", "Wed Oct 21 07:28:00 2026", "21 Oct 2026 07:28:00", "21 Oct 2026 07:28:00 -0000"] {
            assert_eq!(http_date(text), None, "{text}");
        }
        assert_eq!(retry_after_seconds(Some(" 120 ")), Some(120));
        assert_eq!(retry_after_seconds(Some("12345678901")), None);
    }
}
