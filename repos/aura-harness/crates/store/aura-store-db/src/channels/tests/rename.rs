//! Renaming channels: the slug moves, former slugs keep leading to the
//! channel and stay reserved, and a rename can't race another.

use super::support::*;
use crate::cf;
use crate::channels::*;
use std::sync::{Arc, Barrier};

/// An update that only renames to `slug`.
fn rename(slug: &str) -> ChannelUpdate {
    ChannelUpdate {
        slug: Some(slug.to_string()),
        ..ChannelUpdate::default()
    }
}

#[test]
fn a_rename_moves_the_slug_and_the_old_one_still_leads_to_the_channel() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        let ch = create_channel(&channels, "zode", "zns-coord", 0);
        let renamed = channels.update(&ch.id, rename("grid"), ts(5)).unwrap();
        assert_eq!(renamed.slug, "grid", "{mode}");
        assert_eq!(renamed.created_slug.as_deref(), Some("zode"), "{mode}");
        assert_eq!(renamed.slug_at_creation(), "zode", "{mode}");
        assert_eq!(renamed.updated_at, ts(5), "{mode}");
        assert_eq!((&renamed.id, &renamed.title), (&ch.id, &ch.title), "{mode}");
        assert_eq!(channels.get(&ch.id).unwrap().as_ref(), Some(&renamed));
        assert_eq!(channels.by_slug("grid").unwrap().as_ref(), Some(&renamed));
        assert_eq!(
            channels.by_slug("zode").unwrap().as_ref(),
            Some(&renamed),
            "{mode}: the old slug still resolves"
        );
        assert_eq!(channels.list().unwrap(), vec![renamed], "{mode}");
    }
}

#[test]
fn members_and_posts_still_resolve_after_a_rename() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        let ch = create_channel(&channels, "zode", "zns-coord", 0);
        let joiner = agent("zns-joiner", 1).agent_id;
        let joined = member(joiner, MemberRole::Agent, Some(ch.coordinator), 2);
        channels.add_member(&ch.id, &joined).unwrap();
        let posted = channels.append_post(&ch.id, post("hello", 10)).unwrap();

        channels.update(&ch.id, rename("grid"), ts(5)).unwrap();
        let found = channels.by_slug("zode").unwrap().unwrap();
        assert_eq!(found.id, ch.id, "{mode}");
        assert_eq!(channels.channel_of(&joiner).unwrap(), Some(ch.id.clone()));
        assert_eq!(
            channels.channel_of(&ch.coordinator).unwrap(),
            Some(ch.id.clone()),
            "{mode}"
        );
        let members: Vec<_> = channels.members(&found.id).unwrap();
        assert_eq!(members.len(), 2, "{mode}: {members:?}");
        assert_eq!(channels.posts(&found.id, None).unwrap(), vec![posted]);
    }
}

#[test]
fn a_slug_another_channel_has_or_had_is_refused_and_nothing_is_written() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        let first = create_channel(&channels, "zode", "zns-a", 0);
        let other = create_channel(&channels, "grid", "zns-b", 1);
        channels.update(&other.id, rename("mesh"), ts(2)).unwrap();
        let before = raw_values(&store, cf::CHANNELS);
        for taken in ["mesh", "grid"] {
            let update = ChannelUpdate {
                title: Some("Should not land".to_string()),
                ..rename(taken)
            };
            let err = channels.update(&first.id, update, ts(9)).unwrap_err();
            assert!(
                matches!(&err, ChannelError::SlugTaken(slug) if slug == taken),
                "{mode} {taken}: {err:?}"
            );
        }
        assert_eq!(raw_values(&store, cf::CHANNELS), before, "{mode}");
        assert_eq!(channels.get(&first.id).unwrap(), Some(first), "{mode}");
    }
}

#[test]
fn an_invalid_slug_is_refused_and_nothing_is_written() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        let ch = create_channel(&channels, "zode", "zns-coord", 0);
        let before = raw_values(&store, cf::CHANNELS);
        for bad in ["", "Bad", "under_score", "two words", &"a".repeat(41)] {
            let err = channels.update(&ch.id, rename(bad), ts(9)).unwrap_err();
            assert!(
                matches!(&err, ChannelError::InvalidSlug(slug) if slug == bad),
                "{mode} {bad:?}: {err:?}"
            );
        }
        assert_eq!(raw_values(&store, cf::CHANNELS), before, "{mode}");
    }
}

#[test]
fn a_channel_takes_back_its_own_former_slug_and_keeps_its_first() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        let ch = create_channel(&channels, "zode", "zns-coord", 0);
        channels.update(&ch.id, rename("grid"), ts(2)).unwrap();
        channels.update(&ch.id, rename("mesh"), ts(3)).unwrap();
        let back = channels.update(&ch.id, rename("grid"), ts(4)).unwrap();
        assert_eq!(back.slug, "grid", "{mode}");
        assert_eq!(back.created_slug.as_deref(), Some("zode"), "{mode}");
        let same = channels.update(&ch.id, rename("grid"), ts(5)).unwrap();
        assert_eq!(same.slug, "grid", "{mode}: renaming to its slug is a no-op");
        for slug in ["zode", "grid", "mesh"] {
            assert_eq!(
                channels.by_slug(slug).unwrap().map(|c| c.id),
                Some(ch.id.clone()),
                "{mode} {slug}"
            );
        }
    }
}

#[test]
fn a_new_channel_cant_take_a_former_slug() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        let ch = create_channel(&channels, "zode", "zns-a", 0);
        channels.update(&ch.id, rename("grid"), ts(2)).unwrap();
        let err = channels
            .create(new_channel("zode"), &agent("zns-b", 1), ts(3))
            .unwrap_err();
        assert!(matches!(err, ChannelError::SlugTaken(_)), "{mode}: {err:?}");
    }
}

#[test]
fn of_two_racing_renames_to_one_slug_exactly_one_lands() {
    for (mode, store, _dir) in stores() {
        let channels = ChannelStore::for_store(&store);
        let ids: Vec<String> = [("zode", "zns-a"), ("grid", "zns-b")]
            .into_iter()
            .enumerate()
            .map(|(at, (slug, zns))| create_channel(&channels, slug, zns, at as u64).id)
            .collect();
        let barrier = Arc::new(Barrier::new(ids.len()));
        let results: Vec<_> = ids
            .iter()
            .map(|id| {
                let (channels, barrier, id) = (channels.clone(), barrier.clone(), id.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    channels.update(&id, rename("mesh"), ts(5))
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect();
        let landed: Vec<_> = results.iter().filter_map(|r| r.as_ref().ok()).collect();
        assert_eq!(landed.len(), 1, "{mode}: {results:?}");
        let refused = results.iter().filter_map(|r| r.as_ref().err());
        assert!(
            refused
                .clone()
                .all(|err| matches!(err, ChannelError::SlugTaken(_))),
            "{mode}: {results:?}"
        );
        assert_eq!(channels.by_slug("mesh").unwrap().as_ref(), Some(landed[0]));
    }
}

#[test]
fn rows_from_before_renames_read_with_no_created_slug() {
    let record: ChannelRecord = serde_json::from_value(serde_json::json!({
        "id": "id-1",
        "slug": "zode",
        "title": "Zode",
        "description": "",
        "coordinator": crate::agents::derive_agent_id("zns-coord"),
        "created_at": ts(1),
        "updated_at": ts(1),
    }))
    .unwrap();
    assert_eq!(record.created_slug, None);
    assert_eq!(record.slug_at_creation(), "zode");
    let json = serde_json::to_value(&record).unwrap();
    assert!(!json.as_object().unwrap().contains_key("created_slug"));
    let update: ChannelUpdate = serde_json::from_str(r#"{"slug":"grid"}"#).unwrap();
    assert_eq!(update.slug.as_deref(), Some("grid"));
}
