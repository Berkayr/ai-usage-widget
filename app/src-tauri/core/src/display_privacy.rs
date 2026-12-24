//! Account redaction for displayed text. The shared snapshot stays intact.
use crate::json::{Object, Value};
use crate::obj;
use crate::value::{nonblank, text};

const ACCOUNT_FIELDS: [&str; 5] = ["name", "email", "organization", "organisation", "label"];

pub fn public_account(provider: &Object) -> Option<Value> {
    match provider.field("account") {
        Value::Object(account) => {
            let named = ACCOUNT_FIELDS.iter().filter(|key| nonblank(account.field(key)).is_some());
            let fields = named.map(|key| ((*key).to_owned(), account.field(key).clone()));
            let fields: Object = fields.collect();
            (!fields.is_empty()).then(|| fields.into())
        }
        account => nonblank(account).map(|_| account.clone()),
    }
}

struct Hider {
    label: String,
    pools: Vec<String>,
    keep_limit_keys: bool,
}

impl Hider {
    /// `main`, or a number in the order the pools first appear.
    fn pool_number(&mut self, id: String) -> usize {
        self.pools.iter().position(|known| *known == id).unwrap_or_else(|| {
            self.pools.push(id);
            self.pools.len() - 1
        }) + 1
    }

    fn row(&mut self, number: usize, row: &Object) -> Object {
        let kind = row.text("kind");
        let title = match kind {
            Some("session") => "5-hour".to_owned(),
            Some("weekly") => "Weekly".to_owned(),
            _ => format!("Quota {number}"),
        };
        let mut hidden = row.clone().with("label", title);
        if row.contains("kind") && !matches!(kind, Some("session" | "weekly" | "model" | "other")) {
            hidden.set("kind", "other");
        }
        for key in ["raw_label", "limit_label"] {
            hidden.remove(key);
        }
        if !self.keep_limit_keys {
            hidden.set("id", format!("quota-{number}"));
            for key in ["limit_identity", "source_window_id", "source_meter_id"] {
                hidden.remove(key);
            }
        }
        if let Value::Object(pool) = row.field("pool") {
            let raw = pool.field("id");
            let (id, label) = match text(raw) {
                id if id == "main" => (id, self.label.clone()),
                id => {
                    let number = self.pool_number(id);
                    (format!("pool-{number}"), format!("{} · Pool {number}", self.label))
                }
            };
            let id = if self.keep_limit_keys { raw.clone() } else { id.into() };
            hidden.set("pool", obj! { "id" => id, "label" => label });
        }
        hidden
    }

    fn rows(&mut self, rows: &Value) -> Value {
        let Some(items) = rows.as_array() else { return rows.clone() };
        let numbered = items.iter().enumerate().filter_map(|(index, row)| Some((index + 1, row.as_object()?)));
        numbered.map(|(number, row)| self.row(number, row)).collect::<Vec<_>>().into()
    }
}

fn hide(provider: &Object, index: usize, keep_limit_keys: bool) -> Object {
    let label = format!("Account {index}");
    let meta = provider.text("id").and_then(crate::providers::find);
    let mut result = provider.clone();
    result.set("id", meta.map_or_else(|| format!("provider-{index}"), |meta| meta.id.to_owned()));
    result.set("label", meta.map_or(label.as_str(), |meta| meta.label));
    result.set("account", Value::Null);
    for key in [
        "account_id",
        "account_name",
        "email",
        "organization",
        "organization_id",
        "organisation",
        "organisation_id",
        "plan_name",
        "plan_tier",
    ] {
        result.remove(key);
    }
    for key in ["plan", "error"] {
        if result.contains(key) {
            result.set(key, Value::Null);
        }
    }
    let mut hider = Hider { label, pools: Vec::new(), keep_limit_keys };
    for key in ["windows", "meters", "limit_meters"] {
        if let Some(rows) = provider.get(key) {
            result.set(key, hider.rows(rows));
        }
    }
    result
}

/// Project public text. Raw routing keys are kept only for internal formatters.
pub fn private_snapshot(snapshot: &Object, keep_limit_keys: bool) -> Object {
    let Some(providers) = snapshot.field("providers").as_array() else { return snapshot.clone() };
    let hidden = providers.iter().enumerate().map(|(index, provider)| match provider {
        Value::Object(provider) => hide(provider, index + 1, keep_limit_keys).into(),
        other => other.clone(),
    });
    snapshot.clone().with("providers", hidden.collect::<Vec<Value>>())
}
