use super::*;
use crate::parse_settings;
use serde_json::json;

fn fixture() -> Settings {
    let mut root = parse_settings(include_bytes!("fixtures/widget-settings.json"));
    root.theme = "system".into();
    root.widgets = serde_json::from_value::<Settings>(json!({"widgets":[{
        "id":"side-2", "name":"Synthetic side", "placement":{"monitor":"Synthetic display"},
        "overrides":{"theme":"terminal","historyMode":"panel","linux":{"margin":24}}
    }]})).unwrap().widgets;
    root
}

fn value(settings: &Settings) -> Value { serde_json::to_value(settings).unwrap() }

#[test]
fn legacy_fixture_adds_new_defaults_and_preserves_other_bytes_and_omits_empty_widgets() {
    let bytes = include_bytes!("fixtures/widget-settings.json");
    let settings = parse_settings(bytes);
    assert_eq!(settings.history.history_panel_layout, "stacked");
    assert!(settings.limit_visibility.is_empty());
    assert!(!settings.separate_pools);
    let expected = std::str::from_utf8(bytes).unwrap()
        .replacen("{\n", r#"{
  "tray": {
    "enabled": false,
    "provider": "auto",
    "style": "percent",
    "hide_widget": false
  },
  "notifications": {
    "enabled": false,
    "threshold": false,
    "forecast": false,
    "reset": false,
    "use_or_lose": false,
    "thresholds": [
      70,
      90,
      100
    ],
    "forecast_lead_minutes": 30,
    "quiet_start": null,
    "quiet_end": null,
    "webhook": {
      "enabled": false,
      "format": "json"
    }
  },
"#, 1)
        .replace("\"historyEnabled\"",
            "\"status_badge\": {\n    \"enabled\": false\n  },\n  \"privacy\": {\n    \"hide_account\": false\n  },\n  \"historyEnabled\"")
        .replace("\"historyPanelOpen\": false,", "\"historyPanelOpen\": false,\n  \"historyPanelLayout\": \"stacked\",")
        .replace("\"featuredPosition\": \"top\",", "\"featuredPosition\": \"top\",\n  \"showForecast\": true,\n  \"showPaceMarker\": true,\n  \"showPaceDelta\": false,\n  \"localResetTime\": false,\n  \"nativeCollector\": true,")
        .replace("\"showExtraWindows\": true,", "\"showExtraWindows\": true,\n  \"limitVisibility\": {},\n  \"separatePools\": false,");
    assert_eq!(serde_json::to_vec_pretty(&settings).unwrap(), expected.as_bytes());
    let mut with_empty: Value = serde_json::from_slice(bytes).unwrap();
    with_empty["widgets"] = json!([]);
    let restored: Settings = serde_json::from_value(with_empty).unwrap();
    assert_eq!(serde_json::to_vec_pretty(&restored).unwrap(), expected.as_bytes());
}

#[test]
fn effective_and_split_round_trip_without_mutating_root() {
    let root = fixture();
    assert_eq!(value(&effective(&root, "main").unwrap()), value(&root));
    let edited = effective(&root,"side-2").unwrap();
    assert_eq!(edited.theme,"terminal");
    assert_eq!(edited.history.history_mode,"panel");
    assert_eq!(value(&edited)["linux"]["margin"],24);
    assert_eq!(value(&edited)["linux"]["layer"],value(&root)["linux"]["layer"]);
    assert_eq!(edited.placement.disconnected,"hide");
    assert_eq!(value(&split(&root,"side-2",&edited).unwrap()),value(&root));
    let mut changed = edited.clone();
    changed.theme = "system".into();
    changed.history.history_cost = false;
    changed.history.history_panel_layout = "single".into();
    changed.separate_pools = true;
    changed.show_forecast = false;
    changed.show_pace_marker = false;
    changed.show_pace_delta = true;
    changed.limit_visibility.insert("gemini/claude-and-gpt-models".into(), true);
    let saved = split(&root,"side-2",&changed).unwrap();
    let mut actual = value(&effective(&saved,"side-2").unwrap());
    let mut expected = value(&changed);
    actual.as_object_mut().unwrap().remove("widgets");
    expected.as_object_mut().unwrap().remove("widgets");
    assert_eq!(actual, expected);
    assert_eq!(saved.theme, root.theme);
    assert!(!saved.separate_pools);
    assert!(saved.show_forecast && saved.show_pace_marker && !saved.show_pace_delta);
    assert!(saved.limit_visibility.is_empty());
    assert_eq!(value(&split(&root,"main",&changed).unwrap()),value(&changed));
    assert!(effective(&root,"missing").is_err());
    assert!(split(&root,"missing",&changed).is_err());
}

#[test]
fn shared_edits_go_to_root_and_reset_overrides_to_inheritance() {
    let root = fixture();
    let mut edited = effective(&root,"side-2").unwrap();
    edited.theme = root.theme.clone();
    edited.provider_order = vec!["synthetic".into()];
    edited.hidden_providers = vec!["synthetic".into()];
    edited.reactor_motion = true;
    edited.taskbar.enabled = false;
    let mut json = value(&edited);
    json["linux"]["margin"] = value(&root)["linux"]["margin"].clone();
    json["linux"]["layer"] = json!("bottom");
    json["linux"]["monitor"] = json!("Synthetic shared display");
    edited = serde_json::from_value(json).unwrap();
    let saved = split(&root,"side-2",&edited).unwrap();
    assert_eq!(saved.provider_order,edited.provider_order);
    assert_eq!(saved.hidden_providers,edited.hidden_providers);
    assert!(saved.reactor_motion);
    assert!(!saved.taskbar.enabled);
    assert!(!saved.widgets[0].overrides.contains_key("theme"));
    assert_eq!(saved.widgets[0].overrides["linux"],json!({"layer":"bottom"}));
    assert_eq!(value(&saved)["linux"]["monitor"],"Synthetic shared display");
    assert_eq!(value(&saved)["linux"]["layer"],"top");
    let mut invalid = edited;
    invalid.placement.monitor = None;
    assert!(split(&root,"side-2",&invalid).is_err());
}

#[test]
fn invalid_entries_are_skipped_individually_and_hide_is_forced() {
    let mut entries = vec![];
    for id in ["", "main", "Upper", "has space", "é", "abcdefghijklmnopqrstuvwxyz"] {
        entries.push(json!({"id":id,"name":"Synthetic","placement":{"monitor":"Synthetic"}}));
    }
    for monitor in [Value::Null,json!(""),json!("  ")] {
        entries.push(json!({"id":"no-monitor","name":"Synthetic","placement":{"monitor":monitor}}));
    }
    entries.push(json!({"id":"bad","name":"Synthetic","placement":{},"overrides":{"shape":"bad"}}));
    entries.push(json!({"id":"bad-type","name":"Synthetic","placement":{"monitor":"Synthetic"},"overrides":{"dotCount":"bad"}}));
    let good=json!({"id":"side-2","name":"Synthetic","placement":{"monitor":"Synthetic","disconnected":"primary"}});
    entries.extend([good.clone(),good,json!(false)]);
    let mut root = parse_settings(&serde_json::to_vec(&json!({"widgets":entries,"scale":123})).unwrap());
    assert!(root.load_errors.remove("widgets").unwrap().contains("Synthetic (duplicate widget id), Unnamed (invalid widget entry)"));
    assert_eq!(root.scale,123.);
    assert_eq!(root.widgets.len(),1);
    assert_eq!(root.widgets[0].placement.disconnected,"hide");
    let reloaded = parse_settings(&serde_json::to_vec(&root).unwrap());
    assert_eq!(value(&root),value(&reloaded));
}

#[test]
fn only_explicitly_allowed_fields_can_override_root() {
    let mut fields=value(&Settings::default()).as_object().unwrap().clone();
    fields.remove("placement");
    fields.insert("unknown".into(),json!(true));
    fields.insert("historyFutureSharedField".into(),json!(true));
    fields.insert("linux".into(),json!({"layer":"top","margin":9,"monitor":"Rejected"}));
    let root: Settings=serde_json::from_value(json!({"widgets":[{
        "id":"side","name":"Synthetic","placement":{"monitor":"Synthetic"},"overrides":fields.clone()
    }]})).unwrap();
    let overrides=&root.widgets[0].overrides;
    for key in ["taskbar","userPalettes","providerOrder","providerColors","hiddenProviders",
        "reactorMotion",
        "providerPreview","unknown","historyFutureSharedField"] {
        assert!(!overrides.contains_key(key),"{key}");
    }
    assert_eq!(overrides["linux"],json!({"layer":"top","margin":9}));
    for key in fields.keys().filter(|k| overridable(k)) {
        assert!(overrides.contains_key(key),"{key}");
    }
}

#[test]
fn recovery_keeps_widgets_when_a_shared_field_is_damaged() {
    let root=fixture();
    let mut damaged=value(&root);
    damaged["widgetOpacity"]=json!("invalid");
    let recovered=parse_settings(&serde_json::to_vec(&damaged).unwrap());
    assert_eq!(recovered.widgets.len(),1);
    assert_eq!(recovered.widgets[0].overrides,root.widgets[0].overrides);
}

#[test]
fn root_changes_flow_to_inherited_fields_without_touching_other_widgets() {
    let mut root = fixture();
    root.load_errors.insert("userPalettes".into(), "Synthetic palette warning".into());
    let mut second = root.widgets[0].clone();
    second.id = "other".into();
    second.overrides.insert("theme".into(), json!("signal"));
    root.widgets.push(second);
    let mut edited = effective(&root, "side-2").unwrap();
    edited.dot_count = 17;
    edited.provider_colors.insert("synthetic".into(), "#123456".into());
    edited.placement.disconnected = "primary".into();
    let saved = split(&root, "side-2", &edited).unwrap();
    assert_eq!(edited.load_errors, root.load_errors);
    assert_eq!(saved.load_errors, root.load_errors);
    assert_eq!(saved.dot_count, root.dot_count);
    assert_eq!(saved.provider_colors, edited.provider_colors);
    assert_eq!(value(&saved)["widgets"][1], value(&root)["widgets"][1]);
    assert_eq!(effective(&saved, "side-2").unwrap().placement.disconnected, "hide");
    let mut changed_root = saved;
    changed_root.appearance = "dark".into();
    changed_root.theme = "changed-root".into();
    let child = effective(&changed_root, "side-2").unwrap();
    assert_eq!(child.appearance, "dark");
    assert_eq!(child.theme, "terminal");
    assert_eq!(child.dot_count, 17);
}

#[test]
fn malformed_overrides_are_rejected_and_id_length_boundary_is_accepted() {
    let mut entries = vec![];
    for overrides in [json!({"linux":false}), json!({"linux":{"margin":1.5}}),
        json!({"linux":{"margin":2147483648_i64}}), json!({"linux":{"layer":false}}),
        json!({"shape":"invalid"}), json!({"historyEnabled":"invalid"})] {
        entries.push(json!({"id":"bad","name":"Synthetic", "placement":{"monitor":"Synthetic"}, "overrides":overrides}));
    }
    entries.push(json!({"id":"abcdefghijklmnopqrstuvwx","name":"Synthetic", "placement":{"monitor":"Synthetic"}}));
    let root: Settings = serde_json::from_value(json!({"widgets":entries})).unwrap();
    assert_eq!(root.widgets.len(),1);
    assert_eq!(root.widgets[0].id.len(),24);
}

#[test]
fn labels_round_trip_and_reject_path_components() {
    assert_eq!(label(None).unwrap(), MAIN_ID);
    assert_eq!(label(Some(MAIN_ID)).unwrap(), MAIN_ID);
    assert_eq!(label(Some("side-2")).unwrap(), "widget-side-2");
    assert_eq!(id_from_label("widget-side-2").unwrap(), "side-2");
    assert_eq!(id_from_label(MAIN_ID).unwrap(), MAIN_ID);
    let boundary = "a".repeat(24);
    assert_eq!(id_from_label(&label(Some(&boundary)).unwrap()).unwrap(), boundary);
    for id in ["", "../escape", "a/b", "A", "a\\b", "a.b", "a b", "ü", &"a".repeat(25)] {
        assert!(label(Some(id)).is_err(), "{id}");
    }
    for label in ["settings", "widget-", "widget-main", "widget-../escape"] {
        assert!(id_from_label(label).is_err(), "{label}");
    }
}

#[test]
fn sync_creates_and_removes_only_configured_additional_widgets() {
    let root = fixture();
    let existing = vec!["main".into(),"settings".into(),"widget-old".into(),"widget-".into()];
    assert_eq!(sync_decision(&existing, &root.widgets), (vec!["widget-side-2".into()],vec!["widget-old".into()]));
    let labels = vec!["main".into(),"settings".into(),"widget-side-2".into()];
    assert_eq!(sync_decision(&labels, &root.widgets),(vec![],vec![]));
    assert_eq!(sync_decision(&labels, &[]),(vec![],vec!["widget-side-2".into()]));
    assert_eq!(sync_decision(&[], &root.widgets),(vec!["widget-side-2".into()],vec![]));
    assert_eq!(sync_decision(&[], &[]),(vec![],vec![]));
}

#[test]
fn widget_corner_and_position_fields_are_independent() {
    let root = fixture();
    let mut edited = effective(&root, "side-2").unwrap();
    edited.position = "Bottom right".into();
    edited.lock_position = false;
    edited.reserved_top = Some(20);
    edited.reserved_bottom = Some(10);
    edited.placement.x_ratio = 1.;
    edited.placement.y_ratio = 1.;
    edited.placement_editing = true;
    let result = split(&root, "side-2", &edited).unwrap();
    let reloaded: Settings = serde_json::from_value(value(&result)).unwrap();
    let child = effective(&reloaded, "side-2").unwrap();
    assert_eq!(child.position, "Bottom right");
    assert!(!child.lock_position);
    assert!(child.placement_editing);
    assert_eq!(child.reserved_top, Some(20));
    assert_eq!(child.reserved_bottom, Some(10));
    assert_eq!(child.placement.y_ratio, 1.);
    assert_eq!(reloaded.position, root.position);
    assert_eq!(reloaded.reserved_top, root.reserved_top);
    assert_eq!(reloaded.lock_position, root.lock_position);
}

#[cfg(not(target_os = "linux"))]
#[test]
fn malformed_shared_linux_options_do_not_break_windows_widget_edits() {
    for invalid in [Value::Null, json!(false), json!("legacy"), json!([])] {
        let mut root = fixture();
        root.linux = invalid;
        let mut edited = effective(&root, "side-2").unwrap();
        assert_eq!(edited.linux["margin"], 24);
        assert_eq!(edited.linux["layer"], "bottom");
        edited.linux["monitor"] = json!("Synthetic display");
        let saved = split(&root, "side-2", &edited).unwrap();
        assert_eq!(saved.linux["monitor"], "Synthetic display");
        assert_eq!(saved.linux["margin"], 12);
        assert_eq!(effective(&saved, "side-2").unwrap().linux["margin"], 24);
    }
}

#[test]
fn sync_coalesces_requests_and_restarts_after_becoming_idle() {
    let mut requests = SyncRequests::Idle;
    assert!(requests.request());
    for _ in 0..100 {
        assert!(!requests.request());
    }
    assert!(requests.complete());
    assert!(!requests.request());
    assert!(requests.complete());
    assert!(!requests.complete());
    assert!(requests.request());
    assert!(!requests.complete());
}

#[test]
fn sync_services_pending_requests_and_restarts_after_a_worker_panics() {
    let requests = std::sync::Mutex::new(SyncRequests::Idle);
    assert!(requests.lock().unwrap().request());
    let mut attempts = 0;
    sync_until_idle(&requests, || {
        attempts += 1;
        if attempts == 1 {
            assert!(!requests.lock().unwrap().request());
            panic!("Synthetic widget sync panic");
        }
        Ok(())
    });
    assert_eq!(attempts, 2);
    assert!(requests.lock().unwrap().request());
    sync_until_idle(&requests, || panic!("Synthetic widget sync panic with no pending request"));
    assert!(requests.lock().unwrap().request());
}
