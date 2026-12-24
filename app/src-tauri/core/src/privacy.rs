//! Model labels that would reveal a local path or an email address.
use crate::value::strip;

pub fn is_private_model_label(label: &str) -> bool {
    let label = strip(label);
    if ["/", "\\", "~/", "file://"].iter().any(|prefix| label.starts_with(prefix)) || is_windows_path(label) {
        return true;
    }
    label.rsplit_once('@').is_some_and(|(_, domain)| starts_with_domain(domain))
}

pub fn is_windows_path(text: &str) -> bool {
    matches!(text.as_bytes(), [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic())
}

/// `name.name` at the start; more labels or trailing text do not matter.
fn starts_with_domain(text: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    let rest = text.trim_start_matches(word);
    rest.len() < text.len() && rest.strip_prefix('.').is_some_and(|rest| rest.starts_with(word))
}

#[cfg(test)]
mod tests {
    use super::is_private_model_label;

    #[test]
    fn finds_paths_and_addresses() {
        for label in ["/srv/model", " ~/m", "C:\\models\\x", "file://x", "me@example.com", "x@a.b/c"] {
            assert!(is_private_model_label(label), "{label}");
        }
        for label in ["claude-opus-5-5", "model@latest", "a:b", "@", ""] {
            assert!(!is_private_model_label(label), "{label}");
        }
    }
}
