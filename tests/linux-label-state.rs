use super::*;
#[test]
fn shared_destroy_cleanup_removes_only_the_destroyed_label() {
    let gone = "widget-linux-cleanup";
    let kept = "widget-linux-kept";
    for states in [&LAYER, &CLOSED_LAYER, &SETTINGS_OPEN, &HINT_SHOWN] {
        let mut states = states.lock().unwrap();
        states.insert(gone.into(), true);
        states.insert(kept.into(), true);
    }
    LAST_PLACEMENT.with(|slot| {
        slot.borrow_mut().insert(gone.into(), ("Fake".into(), 1, 2, "top".into()));
    });
    PENDING_RESIZE.with(|slot| {
        slot.borrow_mut().insert(gone.into(), (Some(340), Some(600.)));
    });
    MONITOR_WARNING.with(|slot| {
        slot.borrow_mut().insert(gone.into(), None);
    });
    crate::clear_widget_state(gone);
    for states in [&LAYER, &CLOSED_LAYER, &SETTINGS_OPEN, &HINT_SHOWN] {
        let states = states.lock().unwrap();
        assert!(!states.contains_key(gone));
        assert_eq!(states.get(kept), Some(&true));
    }
    LAST_PLACEMENT.with(|slot| assert!(!slot.borrow().contains_key(gone)));
    PENDING_RESIZE.with(|slot| assert!(!slot.borrow().contains_key(gone)));
    MONITOR_WARNING.with(|slot| assert!(!slot.borrow().contains_key(gone)));
    crate::clear_widget_state(kept);
}
#[test]
fn labels_keep_pending_sizes_and_layer_flags_independent() {
    let mut pending = HashMap::new();
    assert!(!merge_resize(&mut pending, "widget-first", Some(340), None));
    assert!(!merge_resize(&mut pending, "widget-second", Some(420), Some(800.)));
    assert!(merge_resize(&mut pending, "widget-first", None, Some(600.)));
    assert_eq!(pending.remove("widget-first"), Some((Some(340), Some(600.))));
    assert_eq!(pending.remove("widget-second"), Some((Some(420), Some(800.))));
    assert!(!merge_resize(&mut pending, "widget-first", None, Some(700.)));
    let flags = Mutex::new(HashMap::from([("widget-first".into(), true)]));
    assert!(flag(&flags, "widget-first"));
    assert!(!flag(&flags, "widget-second"));
}
#[test]
fn placement_cache_is_per_label_and_invalidation_clears_all() {
    let mut cache = HashMap::new();
    let position = ("Synthetic display".into(), 8, 12, "bottom".into());
    assert!(remember_placement(&mut cache, "widget-first", position.clone()));
    assert!(remember_placement(&mut cache, "widget-second", position.clone()));
    assert!(!remember_placement(&mut cache, "widget-first", position.clone()));
    cache.clear();
    assert!(remember_placement(&mut cache, "widget-first", position));
}
