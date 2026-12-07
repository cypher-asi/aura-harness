//! Updating and archiving channels, alone and with another store's rows.

use super::support::*;
use crate::agents::{AgentRecord, AgentStore, RegistryDiff};
use crate::cf;
use crate::channels::*;
use crate::RocksStore;
use rocksdb::WriteBatch;

/// Sets a new title and description at `ts(5)`.
fn retitle(channels: &ChannelStore, id: &str) -> ChannelRecord {
    channels
        .update(
            id,
            ChannelUpdate {
                title: Some("New title".to_string()),
                description: Some("New description".to_string()),
                ..ChannelUpdate::default()
            },
            ts(5),
        )
        .unwrap()
}

fn create_in_project(channels: &ChannelStore) -> ChannelRecord {
    channels
        .create(
            new_channel_in("zode", "proj-a"),
            &agent("zns-coord", 0),
            ts(1),
        )
        .unwrap()
}

/// Stages a joining agent's row into `batch`, for an `update_with`.
fn stage_joiner(store: &RocksStore, batch: &mut WriteBatch) -> AgentRecord {
    let joiner = agent("zns-joiner", 1);
    AgentStore::for_store(store)
        .stage(
            &RegistryDiff {
                agents_put: vec![joiner.clone()],
                ..RegistryDiff::default()
            },
            batch,
        )
        .unwrap();
    joiner
}

/// A retitle with a project.
fn staged_update() -> ChannelUpdate {
    ChannelUpdate {
        title: Some("Staged".to_string()),
        project_id: Some(Some("proj-a".to_string())),
        ..ChannelUpdate::default()
    }
}

#[test]
fn update_sets_title_and_description() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        let ch = create_channel(&channels, "zode", "zns-coord", 0);
        let updated = retitle(&channels, &ch.id);
        assert_eq!(updated.title, "New title", "{mode}");
        assert_eq!(updated.description, "New description", "{mode}");
        assert_eq!(updated.updated_at, ts(5), "{mode}");
        assert_eq!(updated.created_at, ts(1), "{mode}");
        assert_eq!(
            channels.get(&ch.id).unwrap(),
            Some(updated.clone()),
            "{mode}"
        );
    }
}

#[test]
fn update_with_none_leaves_a_field_as_it_is() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        let ch = create_channel(&channels, "zode", "zns-coord", 0);
        retitle(&channels, &ch.id);
        let partial = channels
            .update(
                &ch.id,
                ChannelUpdate {
                    description: Some("Only this".to_string()),
                    ..ChannelUpdate::default()
                },
                ts(6),
            )
            .unwrap();
        assert_eq!(partial.title, "New title", "{mode}");
        assert_eq!(partial.description, "Only this", "{mode}");
    }
}

#[test]
fn archive_marks_the_channel_and_keeps_it_listed() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        let ch = create_channel(&channels, "zode", "zns-coord", 0);
        let archived = channels.archive(&ch.id, ts(9)).unwrap();
        assert!(archived.archived, "{mode}");
        assert_eq!(archived.updated_at, ts(9), "{mode}");
        assert_eq!(channels.list().unwrap(), vec![archived.clone()], "{mode}");
        assert_eq!(channels.by_slug("zode").unwrap(), Some(archived), "{mode}");
    }
}

#[test]
fn update_and_archive_refuse_an_unknown_channel() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        create_channel(&channels, "zode", "zns-coord", 0);
        let err = channels
            .update("no-such-channel", ChannelUpdate::default(), ts(1))
            .unwrap_err();
        assert!(
            matches!(err, ChannelError::UnknownChannel(_)),
            "{mode}: {err:?}"
        );
        let err = channels.archive("no-such-channel", ts(1)).unwrap_err();
        assert!(
            matches!(err, ChannelError::UnknownChannel(_)),
            "{mode}: {err:?}"
        );
    }
}

#[test]
fn update_sets_and_changes_the_project() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        let ch = create_channel(&channels, "zode", "zns-coord", 0);

        let set = channels
            .update(&ch.id, set_project(Some("proj-a")), ts(2))
            .unwrap();
        assert_eq!(set.project_id.as_deref(), Some("proj-a"), "{mode}");
        assert_eq!(set.updated_at, ts(2), "{mode}");
        assert_eq!(set.created_at, ts(1), "{mode}");
        assert_eq!(set.title, ch.title, "{mode}");
        assert_eq!(channels.get(&ch.id).unwrap(), Some(set.clone()), "{mode}");

        let changed = channels
            .update(&ch.id, set_project(Some("proj-b")), ts(3))
            .unwrap();
        assert_eq!(changed.project_id.as_deref(), Some("proj-b"), "{mode}");
        assert_eq!(changed.updated_at, ts(3), "{mode}");
        assert_eq!(
            channels.get(&ch.id).unwrap(),
            Some(changed.clone()),
            "{mode}"
        );
    }
}

#[test]
fn update_leaves_the_project_on_none_and_clears_it_on_some_none() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        let ch = create_channel(&channels, "zode", "zns-coord", 0);
        channels
            .update(&ch.id, set_project(Some("proj-b")), ts(3))
            .unwrap();

        // None leaves the project while the title changes.
        let retitled = channels
            .update(
                &ch.id,
                ChannelUpdate {
                    title: Some("Retitled".to_string()),
                    ..ChannelUpdate::default()
                },
                ts(4),
            )
            .unwrap();
        assert_eq!(retitled.title, "Retitled", "{mode}");
        assert_eq!(retitled.project_id.as_deref(), Some("proj-b"), "{mode}");
        assert_eq!(retitled.updated_at, ts(4), "{mode}");
        assert_eq!(
            channels.get(&ch.id).unwrap(),
            Some(retitled.clone()),
            "{mode}"
        );

        // Some(None) clears it.
        let cleared = channels.update(&ch.id, set_project(None), ts(5)).unwrap();
        assert_eq!(cleared.project_id, None, "{mode}");
        assert_eq!(cleared.title, "Retitled", "{mode}");
        assert_eq!(cleared.updated_at, ts(5), "{mode}");
        assert_eq!(
            channels.get(&ch.id).unwrap(),
            Some(cleared.clone()),
            "{mode}"
        );
        // Clearing again is fine and stays cleared.
        let again = channels.update(&ch.id, set_project(None), ts(6)).unwrap();
        assert_eq!(again.project_id, None, "{mode}");
        assert_eq!(again.updated_at, ts(6), "{mode}");
    }
}

#[test]
fn update_rejects_blank_project_ids_and_writes_nothing() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        let ch = create_in_project(&channels);
        let before = raw_values(&store, cf::CHANNELS);

        for bad in ["", "   "] {
            let err = channels
                .update(
                    &ch.id,
                    ChannelUpdate {
                        title: Some("Should not land".to_string()),
                        description: Some("Nor this".to_string()),
                        project_id: Some(Some(bad.to_string())),
                        placement: Some(ChannelPlacement::Cloud),
                        ..ChannelUpdate::default()
                    },
                    ts(9),
                )
                .unwrap_err();
            assert!(
                matches!(&err, ChannelError::InvalidProjectId(p) if p == bad),
                "{mode} {bad:?}: {err:?}"
            );
            assert_eq!(
                channels.get(&ch.id).unwrap(),
                Some(ch.clone()),
                "{mode} {bad:?}"
            );
        }
        assert_eq!(raw_values(&store, cf::CHANNELS), before, "{mode}");
    }
}

#[test]
fn update_with_lands_another_stores_rows_with_the_record() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        let coord = agent("zns-coord", 0);
        let ch = channels.create(new_channel("zode"), &coord, ts(1)).unwrap();

        let mut joiner = None;
        let updated = channels
            .update_with(&ch.id, staged_update(), ts(5), |batch| {
                joiner = Some(stage_joiner(&store, batch));
                Ok::<(), ChannelError>(())
            })
            .unwrap();
        assert_eq!(updated.title, "Staged", "{mode}");
        assert_eq!(updated.project_id.as_deref(), Some("proj-a"), "{mode}");
        assert_eq!(updated.updated_at, ts(5), "{mode}");
        assert_eq!(updated.created_at, ts(1), "{mode}");
        assert_eq!(channels.get(&ch.id).unwrap(), Some(updated), "{mode}");
        assert_eq!(
            agent_ids(&store),
            vec![coord.agent_id, joiner.unwrap().agent_id],
            "{mode}"
        );
    }
}

#[test]
fn update_with_writes_nothing_when_the_other_rows_fail() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        let coord = agent("zns-coord", 0);
        let ch = channels.create(new_channel("zode"), &coord, ts(1)).unwrap();
        let before = raw_values(&store, cf::CHANNELS);
        let err = channels
            .update_with(&ch.id, staged_update(), ts(5), |batch| {
                stage_joiner(&store, batch);
                Err(ChannelError::UnknownChannel("staging failed".to_string()))
            })
            .unwrap_err();
        assert!(
            matches!(&err, ChannelError::UnknownChannel(why) if why == "staging failed"),
            "{mode}: {err:?}"
        );
        assert_eq!(raw_values(&store, cf::CHANNELS), before, "{mode}");
        assert_eq!(agent_ids(&store), vec![coord.agent_id], "{mode}");
    }
}

#[test]
fn update_with_a_refused_update_stages_and_writes_nothing() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        let coord = agent("zns-coord", 0);
        let ch = create_in_project(&channels);
        let failures: [(&str, ChannelUpdate); 3] = [
            (ch.id.as_str(), set_project(Some("  "))),
            ("no-such-channel", set_project(Some("proj-b"))),
            ("bad/id", set_project(Some("proj-b"))),
        ];
        for (id, update) in failures {
            let mut staged = false;
            let err = channels
                .update_with(id, update, ts(3), |_| {
                    staged = true;
                    Ok::<(), ChannelError>(())
                })
                .unwrap_err();
            assert!(
                matches!(
                    err,
                    ChannelError::InvalidProjectId(_)
                        | ChannelError::UnknownChannel(_)
                        | ChannelError::InvalidId(_)
                ),
                "{mode} {id}: {err:?}"
            );
            assert!(!staged, "{mode} {id}: the other rows are not staged");
        }
        assert_eq!(channels.get(&ch.id).unwrap(), Some(ch), "{mode}");
        assert_eq!(agent_ids(&store), vec![coord.agent_id], "{mode}");
    }
}

#[test]
fn working_folder_survives_reopen_and_follows_project_updates() {
    use std::path::Path;

    for sealed in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let created = {
            let store = open(sealed, dir.path());
            let channels = ChannelStore::for_store(&store);
            let new = NewChannel {
                working_folder: Some("proj-a/nested".into()),
                ..new_channel_in("grid", "proj-a")
            };
            channels.create(new, &agent("zns-coord", 0), ts(1)).unwrap()
        };
        let store = open(sealed, dir.path());
        let channels = ChannelStore::for_store(&store);
        assert_eq!(channels.get(&created.id).unwrap(), Some(created.clone()));
        assert_eq!(
            created.working_folder.as_deref(),
            Some(Path::new("proj-a/nested"))
        );

        for (json, expected) in [
            (r#"{"title":"New title"}"#, Some("proj-a/nested")),
            (r#"{"project_id":"proj-a"}"#, Some("proj-a/nested")),
            (r#"{"working_folder":null}"#, None),
            (r#"{"working_folder":"proj-a/sub"}"#, Some("proj-a/sub")),
            (r#"{"project_id":"proj-b"}"#, None),
            (
                r#"{"project_id":"proj-c","working_folder":"proj-c/sub"}"#,
                Some("proj-c/sub"),
            ),
            (r#"{"project_id":null}"#, None),
        ] {
            let update: ChannelUpdate = serde_json::from_str(json).unwrap();
            assert_eq!(
                serde_json::to_value(&update).unwrap().get("working_folder"),
                serde_json::from_str::<serde_json::Value>(json)
                    .unwrap()
                    .get("working_folder")
            );
            let record = channels.update(&created.id, update, ts(2)).unwrap();
            assert_eq!(
                record.working_folder.as_deref(),
                expected.map(Path::new),
                "{json}"
            );
            assert_eq!(channels.get(&created.id).unwrap(), Some(record));
        }
    }
}

#[test]
fn the_target_branch_is_kept_set_and_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(false, dir.path());
    let channels = ChannelStore::for_store(&store);
    let made = channels
        .create(
            NewChannel {
                target_branch: Some("master".to_string()),
                ..new_channel_in("grid", "proj-a")
            },
            &agent("zns-coord", 0),
            ts(1),
        )
        .unwrap();
    assert_eq!(made.target_branch.as_deref(), Some("master"));
    let set = |target: Option<&str>| ChannelUpdate {
        target_branch: Some(target.map(str::to_string)),
        ..ChannelUpdate::default()
    };
    let changed = channels
        .update(&made.id, set(Some("develop")), ts(2))
        .unwrap();
    assert_eq!(changed.target_branch.as_deref(), Some("develop"));
    let kept = retitle(&channels, &made.id);
    assert_eq!(kept.target_branch.as_deref(), Some("develop"), "untouched");
    let cleared = channels.update(&made.id, set(None), ts(6)).unwrap();
    assert_eq!(cleared.target_branch, None);
    let old: ChannelRecord =
        serde_json::from_str(&serde_json::to_string(&cleared).unwrap()).unwrap();
    assert_eq!(
        old.target_branch, None,
        "rows without the field read as unset"
    );
}
