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

pub(crate) fn provider_label(provider: &Value, index: usize) -> String {
    let name = provider["label"].as_str().unwrap_or_default();
    if account_names(provider).iter().any(|account| name.contains(account)) {
        return format!("Account {}", index + 1);
    }
    match provider["id"].as_str().unwrap_or_default() {
        "claude" => "Claude",
        "codex" => "Codex",
        "gemini" => "Gemini",
        "copilot" => "Copilot",
        "openrouter" => "OpenRouter",
        "deepseek" => "DeepSeek",
        "jetbrains" => "JetBrains",
        "zai" => "Z.ai",
        "moonshot" => "Kimi",
        "siliconflow" => "SiliconFlow",
        "openai_admin" => "OpenAI API",
        "anthropic_admin" => "Anthropic API",
        _ => return format!("Account {}", index + 1),
    }.into()
}

#[cfg(any(windows, test))]
pub(crate) fn snapshot_for_display(mut snapshot: Option<Value>, hide_account: bool) -> Option<Value> {
    if hide_account {
        if let Some(providers) = snapshot.as_mut()
            .and_then(|value| value.get_mut("providers")).and_then(Value::as_array_mut)
        {
            for (index, provider) in providers.iter_mut().enumerate() {
                if !provider.is_object() { continue; }
                let identity = serde_json::json!({"account": provider["account"]});
                let names = account_names(&identity);
                provider["label"] = provider_label(provider, index).into();
                provider["account"] = Value::Null;
                provider["plan"] = Value::Null;
                provider["error"] = Value::Null;
                for field in ["windows", "meters", "limit_meters"] {
                    if let Some(rows) = provider[field].as_array_mut() {
                        for (row_index, row) in rows.iter_mut().filter(|row| row.is_object()).enumerate() {
                            let old = row["label"].as_str().unwrap_or_default();
                            let label = if names.iter().any(|account| old.contains(account)) {
                                format!("Account {}", index + 1)
                            } else if row["kind"] == "session" {
                                "5-hour".into()
                            } else if row["kind"] == "weekly" {
                                "Weekly".into()
                            } else {
                                format!("Quota {}", row_index + 1)
                            };
                            row["label"] = label.into();
                            row["raw_label"] = Value::Null;
                            row["limit_label"] = Value::Null;
                            if row["pool"].is_object() {
                                row["pool"]["label"] = "Quota pool".into();
                            }
                        }
                    }
                }
            }
        }
    }
    snapshot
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

#[cfg(test)]
#[test]
fn taskbar_privacy_hides_plan_and_pool_text_without_account_metadata() {
    let snapshot = serde_json::json!({"providers":[{
        "id":"claude", "label":"FictionalTeam", "plan":"FictionalTeam Enterprise",
        "windows":[{"id":"scoped", "label":"FictionalTeam", "pool":{"id":"fixture-pool", "label":"FictionalTeam"}}]
    }]});
    assert!(!snapshot_for_display(Some(snapshot), true).unwrap().to_string().contains("FictionalTeam"));
}
