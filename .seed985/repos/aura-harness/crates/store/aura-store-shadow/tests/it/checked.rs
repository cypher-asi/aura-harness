//! Read mode's trust: an agent is verified before its copy is trusted,
//! and dropped on any doubt.

use crate::pg::TestDb;
use crate::sync::{commit, commit_saying, local};
use aura_core_types::AgentId;
use aura_db::ensure_personal_org;
use aura_store_shadow::{CheckedHeads, ShadowError, ShadowSync};
use std::sync::Arc;

#[tokio::test]
async fn a_synced_agent_is_trusted_up_to_the_copy_and_follows_it() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let agent = AgentId::new([1; 32]);
    commit(&store, agent, 6);
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let checked = CheckedHeads::default();
    let sync = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant)
        .unwrap()
        .with_checked(checked.clone());
    assert_eq!(checked.get(agent), None);
    for report in sync.sync_all().await {
        report.unwrap();
    }
    assert_eq!(checked.get(agent), Some(6));
    commit(&store, agent, 2);
    for report in sync.sync_all().await {
        report.unwrap();
    }
    assert_eq!(checked.get(agent), Some(8));
    db.close().await;
}

#[tokio::test]
async fn a_copy_that_disagrees_is_never_trusted() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let agent = AgentId::new([2; 32]);
    let (_one, first) = local();
    commit(&first, agent, 3);
    let sync = ShadowSync::new(Arc::clone(&first), db.app.clone(), tenant).unwrap();
    sync.sync_agent(agent).await.unwrap();
    drop(sync);

    let (_two, other) = local();
    commit_saying(&other, agent, 5, "another prompt");
    let checked = CheckedHeads::default();
    let sync = ShadowSync::new(Arc::clone(&other), db.app.clone(), tenant)
        .unwrap()
        .with_checked(checked.clone());
    let reports = sync.sync_all().await;
    assert!(
        matches!(reports[..], [Err(ShadowError::Diverged { seq: 1, .. })]),
        "{reports:?}"
    );
    assert_eq!(checked.get(agent), None);
    db.close().await;
}
