//! The release feed through the event loop: a page request is answered
//! with the stored records newest first, of the kind asked for, and
//! continues through its cursor.

use super::*;
use aura_store_db::release_feed::{
    Classification, ReleaseFeedQuery, ReleaseFeedStore, ReleaseKind, ReleaseRecord,
};
use aura_ui::events::{ReleaseFeedRequest, ReleaseFeedUpdate};
use std::time::Duration;

fn landed(sha: &str, landed_ms: u64, kind: ReleaseKind) -> ReleaseRecord {
    ReleaseRecord {
        merge_commit: sha.to_string(),
        landed_ms,
        repo: "repo".to_string(),
        target: "main".to_string(),
        kind,
        title: format!("Change {sha}"),
        summary: "What changed.".to_string(),
        area: "chat".to_string(),
        pr: None,
        branch: None,
        author: None,
        entry: None,
        classified: Classification::Fallback {
            reason: "backfill".to_string(),
        },
        reclassify: None,
    }
}

/// The next release feed update the UI is sent.
async fn next_update(commands: &mut mpsc::Receiver<UiCommand>) -> ReleaseFeedUpdate {
    let wait = async {
        loop {
            match commands.recv().await.expect("the UI channel is open") {
                UiCommand::ReleaseFeed(update) => return update,
                _ => continue,
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .expect("a release feed update")
}

fn commits(update: &ReleaseFeedUpdate) -> Vec<String> {
    match update {
        ReleaseFeedUpdate::Page { page, .. } => page
            .records
            .iter()
            .map(|record| record.merge_commit.clone())
            .collect(),
        other => panic!("not a page: {other:?}"),
    }
}

#[tokio::test]
async fn a_page_request_gets_the_stored_records_newest_first_and_filtered() {
    let (fixture, mut commands) = fixture();
    let store = ReleaseFeedStore::for_store(&fixture.store);
    for (sha, at, kind) in [
        ("aaaa01", 1, ReleaseKind::Fix),
        ("aaaa02", 3, ReleaseKind::Feature),
        ("aaaa03", 2, ReleaseKind::Fix),
    ] {
        store.insert_new(&landed(sha, at, kind)).unwrap();
    }
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let ask = |query| UiEvent::ReleaseFeed(ReleaseFeedRequest::Page(query));

    let first = ReleaseFeedQuery {
        limit: 2,
        ..ReleaseFeedQuery::default()
    };
    handle_ui_event(&mut state, ask(first.clone()), &links).await;
    let update = next_update(&mut commands).await;
    assert_eq!(commits(&update), ["aaaa02", "aaaa03"]);
    let ReleaseFeedUpdate::Page { query, page } = update else {
        unreachable!("checked above");
    };
    assert_eq!(query, first);

    let rest = ReleaseFeedQuery {
        before: page.next,
        ..first
    };
    handle_ui_event(&mut state, ask(rest), &links).await;
    assert_eq!(commits(&next_update(&mut commands).await), ["aaaa01"]);

    let fixes = ReleaseFeedQuery::newest(Some(ReleaseKind::Fix));
    handle_ui_event(&mut state, ask(fixes), &links).await;
    assert_eq!(
        commits(&next_update(&mut commands).await),
        ["aaaa03", "aaaa01"]
    );
}

#[tokio::test]
async fn without_a_database_a_request_is_answered_failed() {
    let (sender, mut commands) = mpsc::channel(4);
    let query = ReleaseFeedQuery::default();
    crate::event_loop::release_feed::answer(None, sender, ReleaseFeedRequest::Page(query.clone()))
        .await;
    match next_update(&mut commands).await {
        ReleaseFeedUpdate::Failed { query: asked, .. } => assert_eq!(asked, query),
        other => panic!("not refused: {other:?}"),
    }
}
