//! Read events must never feed back into the reader. Keep at most one pending wakeup.
use notify::{event::{ModifyKind, RenameMode}, Event, EventKind};
use std::{hash::{Hash, Hasher}, path::Path};

pub fn relevant(event: &Event, path: &Path) -> bool {
    if matches!(event.kind, EventKind::Modify(ModifyKind::Name(RenameMode::Both))) {
        // Notify lists the source first and the destination second.
        return event.paths.get(1).is_some_and(|destination| destination == path);
    }

    // ReadDirectoryChangesW reports content writes as Modify(Any); explicit
    // metadata/access events stay excluded, and the fingerprint rejects no-op writes.
    let changed = matches!(event.kind, EventKind::Create(_) | EventKind::Modify(ModifyKind::Data(_))
        | EventKind::Modify(ModifyKind::Any)
        | EventKind::Modify(ModifyKind::Name(RenameMode::To | RenameMode::Any)));
    changed && event.paths.iter().any(|p| p == path)
}

#[derive(Default)]
pub struct Fingerprint(Option<(Option<serde_json::Value>, u64)>);
impl Fingerprint {
    pub fn changed(&mut self, snapshot: &Option<serde_json::Value>) -> bool {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        serde_json::to_string(snapshot).unwrap_or_default().hash(&mut hash);
        let next = (snapshot.as_ref().and_then(|s| s.get("generated_at").cloned()), hash.finish());
        if self.0.as_ref() == Some(&next) { return false; }
        self.0 = Some(next); true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{AccessKind, AccessMode, DataChange, MetadataKind, CreateKind};
    #[test]
    fn only_snapshot_content_events_wake_reader() {
        let path=Path::new("/fixture/snapshot.json");
        for kind in [EventKind::Access(AccessKind::Open(AccessMode::Read)), EventKind::Access(AccessKind::Close(AccessMode::Read)), EventKind::Access(AccessKind::Read), EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any)), EventKind::Modify(ModifyKind::Name(RenameMode::From))] {
            assert!(!relevant(&Event::new(kind).add_path(path.into()),path));
        }
        for kind in [EventKind::Modify(ModifyKind::Any), EventKind::Create(CreateKind::File), EventKind::Modify(ModifyKind::Data(DataChange::Any)), EventKind::Modify(ModifyKind::Name(RenameMode::To))] {
            assert!(relevant(&Event::new(kind).add_path(path.into()),path));
            assert!(!relevant(&Event::new(kind).add_path("/fixture/snapshot.json.tmp".into()),path));
        }
    }

    #[test]
    fn atomic_rename_into_snapshot_path_wakes_reader() {
        let path = Path::new("/fixture/snapshot.json");
        let event = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path("/fixture/snapshot.json.tmp".into())
            .add_path(path.into());

        assert!(relevant(&event, path));
    }

    #[test]
    fn rename_away_from_snapshot_path_does_not_wake_reader() {
        let path = Path::new("/fixture/snapshot.json");
        let event = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path(path.into())
            .add_path("/fixture/snapshot.json.bak".into());

        assert!(!relevant(&event, path));
    }

    #[test]
    fn paired_rename_requires_a_destination_path() {
        let path = Path::new("/fixture/snapshot.json");
        let event = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)));

        assert!(!relevant(&event, path));
        assert!(!relevant(&event.add_path(path.into()), path));
    }

    #[test]
    fn atomic_rename_into_snapshot_path_wakes_reader() {
        let path = Path::new("/fixture/snapshot.json");
        let event = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path(path.with_extension("tmp"))
            .add_path(path.into());
        assert!(relevant(&event, path));
    }

    #[test]
    fn paired_rename_between_sibling_files_does_not_wake_reader() {
        let path = Path::new("/fixture/snapshot.json");
        let event = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path(path.with_extension("tmp"))
            .add_path(path.with_extension("bak"));
        assert!(!relevant(&event, path));
    }

    #[test]
    fn rename_without_a_direction_wakes_reader_only_for_snapshot_path() {
        let path = Path::new("/fixture/snapshot.json");
        let kind = EventKind::Modify(ModifyKind::Name(RenameMode::Any));
        assert!(relevant(&Event::new(kind).add_path(path.into()), path));
        assert!(!relevant(&Event::new(kind).add_path(path.with_extension("tmp")), path));
    }

    #[test]
    #[ignore = "A paired rename currently treats its source path as a content update"]
    fn rename_away_from_snapshot_path_does_not_wake_reader() {
        let path = Path::new("/fixture/snapshot.json");
        let event = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path(path.into())
            .add_path(path.with_extension("bak"));
        assert!(!relevant(&event, path));
    }

    #[test]
    fn fingerprint_emits_absence_and_reappearance_once_each() {
        let mut fingerprint = Fingerprint::default();
        let snapshot = Some(serde_json::json!({"providers": [1]}));
        assert!(fingerprint.changed(&snapshot));
        assert!(fingerprint.changed(&None));
        assert!(!fingerprint.changed(&None));
        assert!(fingerprint.changed(&snapshot));
        assert!(!fingerprint.changed(&snapshot));
    }

    #[test]
    fn detects_content_changes_even_with_same_timestamp() {
        let mut state=Fingerprint::default();
        let first=Some(serde_json::json!({"generated_at":"fixture", "providers":[1]}));
        assert!(state.changed(&first)); assert!(!state.changed(&first));
        assert!(state.changed(&Some(serde_json::json!({"generated_at":"fixture", "providers":[2]}))));
    }

    #[test]
    fn skips_formatting_only_changes() {
        let mut state = Fingerprint::default();
        let compact = Some(serde_json::from_str(r#"{"providers":[1]}"#).unwrap());
        let formatted = Some(serde_json::from_str("{\n  \"providers\": [ 1 ]\n}").unwrap());
        assert!(state.changed(&compact));
        assert!(!state.changed(&formatted));
    }

    #[test]
    fn fingerprint_emits_absence_and_reappearance_once_each() {
        let mut state = Fingerprint::default();
        let snapshot = Some(serde_json::json!({"generated_at": "fixture", "providers": [1]}));
        assert!(state.changed(&snapshot));
        assert!(state.changed(&None));
        assert!(!state.changed(&None));
        assert!(state.changed(&snapshot));
        assert!(!state.changed(&snapshot));
    }

    #[test]
    fn ambiguous_rename_requires_the_snapshot_path() {
        let path = Path::new("/fixture/snapshot.json");
        let event = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Any)));
        assert!(!relevant(&event, path));
        let event = event.add_path("/fixture/other.json".into());
        assert!(!relevant(&event, path));
        assert!(relevant(&event.add_path(path.into()), path));
    }
}
