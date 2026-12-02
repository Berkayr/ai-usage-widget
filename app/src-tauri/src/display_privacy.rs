use serde_json::Value;

pub(crate) fn account_names(provider: &Value) -> Vec<&str> {
    let account = &provider["account"];
    let mut names = if let Some(name) = account.as_str() {
        vec![name]
    } else {
        ["name", "email", "organization", "organisation", "label"]
            .iter().filter_map(|field| account[*field].as_str()).collect()
    };
    names.retain(|name| !name.trim().is_empty());
    names.sort_unstable_by_key(|name| std::cmp::Reverse(name.len()));
    names.dedup();
    names
}

pub(crate) fn redact_label(mut value: String, names: &[&str], label: &str) -> String {
    for name in names {
        value = value.replace(name, label);
    }
    value
}

#[cfg(any(windows, test))]
pub(crate) fn snapshot_for_display(mut snapshot: Option<Value>, hide_account: bool) -> Option<Value> {
    if hide_account {
        if let Some(value) = snapshot.as_mut() { redact_snapshot(value); }
    }
    snapshot
}

#[cfg(any(windows, test))]
fn redact_snapshot(snapshot: &mut Value) {
    fn redact(value: &mut Value, names: &[&str], label: &str) {
        match value {
            Value::String(text) => *text = redact_label(std::mem::take(text), names, label),
            Value::Array(values) => values.iter_mut().for_each(|child| redact(child, names, label)),
            Value::Object(fields) => {
                for (key, child) in fields {
                    if key == "account" { *child = Value::Null; }
                    else { redact(child, names, label); }
                }
            }
            _ => {}
        }
    }

    if let Some(providers) = snapshot["providers"].as_array_mut() {
        for (index, provider) in providers.iter_mut().enumerate() {
            if provider["account"].is_null() { continue; }
            let account = provider["account"].clone();
            let identity = serde_json::json!({"account": account});
            let names = account_names(&identity);
            redact(provider, &names, &format!("Account {}", index + 1));
        }
    }
}

#[cfg(test)]
#[test]
fn taskbar_display_snapshot_redacts_saved_identity_and_nested_labels() {
    let email = "fictional-owner@example.invalid";
    let snapshot = serde_json::json!({"providers":[
        {"id":"claude","account":{"email":email},"windows":[{"label":email}]}
    ]});
    assert_eq!(snapshot_for_display(Some(snapshot.clone()), false), Some(snapshot.clone()));
    let hidden = snapshot_for_display(Some(snapshot), true).unwrap();
    let provider = &hidden["providers"][0];
    assert_eq!(provider["account"], Value::Null);
    assert_eq!(provider["windows"][0]["label"], "Account 1");
    assert!(!hidden.to_string().contains(email));
}
