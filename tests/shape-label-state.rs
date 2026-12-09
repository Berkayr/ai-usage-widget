use super::*;
#[test]
fn shared_destroy_cleanup_invalidates_pending_shape_work() {
    let first = "widget-cleanup-first";
    let second = "widget-cleanup-second";
    let pending = state(first);
    let other = state(second);
    {
        let mut sizes = crate::REQUESTED_SIZE.lock().unwrap();
        sizes.insert(first.into(), (340, 560));
        sizes.insert(second.into(), (480, 120));
    }
    crate::clear_widget_state(first);
    {
        let sizes = crate::REQUESTED_SIZE.lock().unwrap();
        assert!(!sizes.contains_key(first));
        assert_eq!(sizes.get(second), Some(&(480, 120)));
    }
    assert!(!is_current(first, &pending));
    assert!(is_current(second, &other));
    let replacement = state(first);
    assert!(is_current(first, &replacement));
    assert!(!is_current(first, &pending));
    crate::clear_widget_state(first);
    crate::clear_widget_state(second);
}
#[test]
fn labels_keep_shape_cache_onboarding_and_debounce_independent() {
    let mut states = HashMap::new();
    let first = state_for(&mut states, "widget-first");
    let second = state_for(&mut states, "widget-second");
    first.onboarding.store(true, Ordering::SeqCst);
    first.running.store(true, Ordering::SeqCst);
    first.revision.fetch_add(1, Ordering::SeqCst);
    *first.last.lock().unwrap() = Some((Shape::Circle, 100, 100, 0, 0));
    assert!(!second.onboarding.load(Ordering::SeqCst));
    assert!(!second.running.load(Ordering::SeqCst));
    assert_eq!(second.revision.load(Ordering::SeqCst), 0);
    assert!(second.last.lock().unwrap().is_none());
    let again = state_for(&mut states, "widget-first");
    assert!(Arc::ptr_eq(&first, &again));
    assert!(again.onboarding.load(Ordering::SeqCst));
    assert_eq!(again.revision.load(Ordering::SeqCst), 1);
    assert!(*again.last.lock().unwrap() == Some((Shape::Circle, 100, 100, 0, 0)));
}
