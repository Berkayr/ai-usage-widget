use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    sync::{mpsc, OnceLock},
    thread,
    time::Duration,
};
use tauri::WebviewWindow;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct NotificationSettings {
    enabled: bool,
    threshold: bool,
    forecast: bool,
    reset: bool,
    use_or_lose: bool,
    thresholds: Vec<u8>,
    forecast_lead_minutes: u16,
    quiet_start: Option<String>,
    quiet_end: Option<String>,
    webhook: WebhookSettings,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            threshold: false,
            forecast: false,
            reset: false,
            use_or_lose: false,
            thresholds: vec![70, 90, 100],
            forecast_lead_minutes: 30,
            quiet_start: None,
            quiet_end: None,
            webhook: WebhookSettings::default(),
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct WebhookSettings {
    enabled: bool,
    format: WebhookFormat,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum WebhookFormat {
    #[default]
    Json,
    Slack,
    Discord,
}

fn notify(args: &[&str], input: Option<Vec<u8>>, timeout: u64) -> Result<Value, String> {
    let extra: Vec<_> = args.iter().map(|arg| (*arg).into()).collect();
    let command = super::collector_command("notify", &extra)?;
    let bytes = super::collector::run_with_input(command, Duration::from_secs(timeout), input)?;
    serde_json::from_slice(&bytes).map_err(|_| "Notification result unavailable".into())
}

pub(super) fn enqueue(events: Value) {
    static QUEUE: OnceLock<mpsc::Sender<Value>> = OnceLock::new();
    if events.as_array().is_none_or(Vec::is_empty) {
        return;
    }
    let queue = QUEUE.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<Value>();
        thread::spawn(move || {
            let mut worker_failed = false;
            for batch in receiver {
                let timeout = 15
                    + batch
                        .as_array()
                        .map_or(0, |events| events.len() as u64 * 11);
                let result = notify(
                    &["--deliver", "--report"],
                    Some(batch.to_string().into_bytes()),
                    timeout,
                );
                if let Ok(result) = result {
                    worker_failed = false;
                    for channel in ["desktop", "webhook"] {
                        if result["failures"]
                            .as_array()
                            .is_some_and(|failures| failures.iter().any(|value| value == channel))
                        {
                            eprintln!("AI Usage {channel} notification failed.");
                        }
                    }
                } else if !worker_failed {
                    eprintln!("AI Usage notification worker failed.");
                    worker_failed = true;
                }
            }
        });
        sender
    });
    let _ = queue.send(events);
}

fn settings_only(window: &WebviewWindow) -> Result<(), String> {
    if window.label() == "settings" {
        Ok(())
    } else {
        Err("Notification controls are available in Settings".into())
    }
}

#[tauri::command]
pub(super) async fn get_webhook_status(window: WebviewWindow) -> Result<Value, String> {
    settings_only(&window)?;
    super::run_collector_worker("Webhook settings unavailable", || {
        notify(&["--webhook-status"], None, 10)
    })
    .await
}

#[tauri::command]
pub(super) async fn save_webhook_url(
    window: WebviewWindow,
    url: Option<String>,
) -> Result<Value, String> {
    settings_only(&window)?;
    super::run_collector_worker("Webhook settings unavailable", move || {
        let (mode, input) = match url {
            Some(url) if url.len() <= 4096 => ("--set-webhook", Some(url.into_bytes())),
            Some(_) => return Err("Webhook URL is too long".into()),
            None => ("--clear-webhook", None),
        };
        notify(&[mode], input, 10)
            .map_err(|_| "Unable to save webhook URL. Check the URL and local secrets file.".into())
    })
    .await
}

#[tauri::command]
pub(super) async fn send_test_notification(window: WebviewWindow) -> Result<(), String> {
    settings_only(&window)?;
    let result = super::run_collector_worker("Test notification unavailable", || {
        notify(&["--test", "--desktop-only", "--report"], None, 10)
    })
    .await?;
    if result["results"]["desktop"] == true {
        Ok(())
    } else {
        Err("Test notification failed. Check your desktop notification service.".into())
    }
}
