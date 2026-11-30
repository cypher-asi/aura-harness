//! The stores made of whole column families (settings, memories,
//! channels...) against a real local store and a throwaway Postgres.

use crate::pg::TestDb;
use crate::sync::local;
use aura_db::ensure_personal_org;
use aura_store_db::RocksStore;
use aura_store_shadow::{Domain, DomainFinding, Families, FamilyGroup, ShadowSync};
use std::sync::Arc;

async fn syncing(db: &TestDb, store: &Arc<RocksStore>, group: &'static FamilyGroup) -> ShadowSync {
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let domain: Arc<dyn Domain> = Arc::new(Families::new(Arc::clone(store), group));
    ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_domains(vec![domain])
}

/// The one domain's check, after asserting it is `finding`.
async fn assert_finding(
    sync: &ShadowSync,
    finding: DomainFinding,
) -> aura_store_shadow::DomainCheck {
    let report = sync.verify_all().await;
    let check = report.domains[0].clone();
    assert_eq!(check.finding(), finding, "{check:?}");
    check
}

#[tokio::test]
async fn the_agent_settings_are_copied_and_follow_a_delete() {
    use aura_store_db::ReadStore as _;

    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let defaults = aura_core_types::UserToolDefaults::default();
    store.put_user_tool_defaults("u1", &defaults).unwrap();
    store.put_user_tool_defaults("u2", &defaults).unwrap();
    let sync = syncing(&db, &store, &aura_store_shadow::SETTINGS).await;

    let sent = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((sent.domain, sent.rows, sent.sent), ("settings", 2, 2));
    assert_finding(&sync, DomainFinding::Match).await;
    store.delete_user_tool_defaults("u2").unwrap();
    let follow = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((follow.rows, follow.sent, follow.deleted), (1, 0, 1));
    assert_eq!(
        assert_finding(&sync, DomainFinding::Match).await.matching,
        1
    );
    db.close().await;
}

#[tokio::test]
async fn memories_are_copied_as_the_record_folds_them() {
    use aura_core_types::memory::{MemoryAuthor, MemoryChange, MemoryPayload};
    use aura_core_types::{AgentId, MemoryId, RecordEntry, Transaction};
    use aura_store_db::WriteStore as _;

    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let agent = AgentId::new([8; 32]);
    let change = MemoryChange::Add {
        id: MemoryId::generate(),
        text: "the build uses nextest".into(),
        tags: Vec::new(),
    };
    let payload = MemoryPayload::new(change, MemoryAuthor::User, None, 10);
    let entry = RecordEntry::builder(1, Transaction::memory(agent, &payload)).build();
    store.append_entry_direct(agent, 1, &entry).unwrap();
    let sync = syncing(&db, &store, &aura_store_shadow::MEMORIES).await;

    let sent = sync.sync_domains().await.remove(0).unwrap();
    assert!(sent.rows >= 1 && sent.sent == sent.rows, "{sent:?}");
    assert_eq!(
        assert_finding(&sync, DomainFinding::Match).await.domain,
        "memories"
    );
    let bodies: Vec<Vec<u8>> = sqlx::query_scalar("SELECT body FROM keyed_rows")
        .fetch_all(&db.admin)
        .await
        .unwrap();
    assert!(bodies
        .iter()
        .all(|b| !String::from_utf8_lossy(b).contains("nextest")));
    db.close().await;
}

/// A channel in `store` with posts saying `texts`; returns the store of
/// channels and the channel's id.
fn channel_with_posts(store: &RocksStore, texts: &[&str]) -> (aura_store_db::ChannelStore, String) {
    use aura_store_db::agents::{derive_agent_id, AgentRecord};
    use aura_store_db::{ChannelStore, NewChannel};
    use chrono::DateTime;

    let channels = ChannelStore::for_store(store);
    let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
    let coordinator = AgentRecord {
        agent_id: derive_agent_id("coo"),
        zns_id: "coo".to_string(),
        name: "coordinator".to_string(),
        created_at: now,
        position: 0,
        definition: None,
        parent: None,
        project_id: None,
        folder: None,
        archived: false,
        removed: false,
        title: None,
        code: None,
        subtitle: None,
        archived_at: None,
        spawned_by: None,
    };
    let new = NewChannel {
        slug: "aura".to_string(),
        title: "aura".to_string(),
        ..NewChannel::default()
    };
    let channel = channels.create(new, &coordinator, now).unwrap();
    for (at_ms, text) in (1..).zip(texts) {
        channels
            .append_post(&channel.id, post(text, at_ms))
            .unwrap();
    }
    (channels, channel.id)
}

fn post(text: &str, at_ms: u64) -> aura_store_db::NewPost {
    aura_store_db::NewPost {
        author: aura_store_db::PostAuthor::User,
        text: text.to_string(),
        mentions: Vec::new(),
        reply_to: None,
        at_ms,
        planner: None,
    }
}

#[tokio::test]
async fn a_channel_its_members_and_its_posts_are_copied_and_new_posts_follow() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let (channels, channel) = channel_with_posts(&store, &["first", "second"]);
    let sync = syncing(&db, &store, &aura_store_shadow::CHANNELS).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(first.sent, first.rows);
    assert_finding(&sync, DomainFinding::Match).await;
    channels.append_post(&channel, post("third", 3)).unwrap();
    let behind = assert_finding(&sync, DomainFinding::Behind).await;
    assert!(behind.to_sync >= 1, "{behind:?}");
    let next = sync.sync_domains().await.remove(0).unwrap();
    assert!(
        next.sent >= 1 && next.sent < next.rows,
        "only what changed: {next:?}"
    );
    assert_finding(&sync, DomainFinding::Match).await;
    db.close().await;
}

#[tokio::test]
async fn a_workflow_and_its_runs_are_copied_and_a_deleted_one_goes() {
    use aura_core_workflows::{
        Graph, IgnitionFireKind, RunEvent, RunId, Workflow, WorkflowId, WorkflowVersion,
    };
    use aura_store_db::workflows::WorkflowStore;

    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let workflows = WorkflowStore::for_store(&store);
    let id = WorkflowId::new("nightly").unwrap();
    workflows
        .create(&Workflow {
            id: id.clone(),
            name: "Nightly".to_string(),
            description: String::new(),
            version: WorkflowVersion(1),
            enabled: false,
            graph: Graph::default(),
            project_id: None,
            created_at_ms: 1,
            updated_at_ms: 1,
        })
        .unwrap();
    let started = RunEvent::Started {
        run_id: RunId::new("run-1").unwrap(),
        workflow_id: id.clone(),
        version: WorkflowVersion(1),
        fired_by: IgnitionFireKind::Manual,
        at_ms: 5,
    };
    workflows.record(&[started], 10).unwrap();
    let sync = syncing(&db, &store, &aura_store_shadow::WORKFLOWS).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(first.domain, "workflows");
    assert!(first.rows >= 3 && first.sent == first.rows, "{first:?}");
    assert_finding(&sync, DomainFinding::Match).await;
    assert!(workflows.delete(&id).unwrap());
    let gone = sync.sync_domains().await.remove(0).unwrap();
    assert!(gone.deleted >= 1, "{gone:?}");
    assert_finding(&sync, DomainFinding::Match).await;
    db.close().await;
}
