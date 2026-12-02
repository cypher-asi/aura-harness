//! The channels against a real local store and a throwaway Postgres: the
//! first copy, a resumed one, verification and its sealed columns.

use crate::pg::TestDb;
use crate::sync::local;
use aura_db::{ensure_personal_org, Table, Uuid};
use aura_store_db::agents::{derive_agent_id, AgentRecord};
use aura_store_db::{
    ChannelStore, MemberRecord, MemberRole, NewChannel, NewPost, PostAuthor, RocksStore,
};
use aura_store_shadow::stores::channels::{Channels, CHANNELS, CHANNEL_MEMBERS, CHANNEL_POSTS};
use aura_store_shadow::{Domain, DomainFinding, ShadowSync};
use chrono::DateTime;
use std::sync::Arc;

const KINDS: [Table; 3] = [CHANNELS, CHANNEL_MEMBERS, CHANNEL_POSTS];

/// A copied row as stored: kind, key, digest and sealed body.
type StoredRow = (i16, Vec<u8>, Vec<u8>, Vec<u8>);

fn coordinator(zns: &str) -> AgentRecord {
    AgentRecord {
        agent_id: derive_agent_id(zns),
        zns_id: zns.to_string(),
        name: zns.to_string(),
        created_at: DateTime::from_timestamp(1_700_000_000, 0).unwrap(),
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
        plan_limit_fallback: None,
    }
}

/// A post long enough that its sealed body has a byte 30.
fn post(n: u64) -> NewPost {
    NewPost {
        author: PostAuthor::User,
        text: format!("marker-post-{n}: please fix the failing build"),
        mentions: Vec::new(),
        reply_to: None,
        at_ms: n,
        planner: None,
    }
}

/// A channel `slug` run by `coo-{slug}` with `posts` posts; its id.
fn channel(channels: &ChannelStore, slug: &str, posts: u64) -> String {
    let new = NewChannel {
        slug: slug.to_string(),
        title: format!("marker-title {slug}"),
        ..NewChannel::default()
    };
    let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
    let made = channels
        .create(new, &coordinator(&format!("coo-{slug}")), now)
        .unwrap();
    for n in 1..=posts {
        channels.append_post(&made.id, post(n)).unwrap();
    }
    made.id
}

async fn syncing(db: &TestDb, store: &Arc<RocksStore>, writer: Uuid) -> ShadowSync {
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let domain: Arc<dyn Domain> = Arc::new(Channels::new(Arc::clone(store)));
    ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(writer)
        .with_domains(vec![domain])
}

/// `writer`'s copied rows of `table`.
async fn copied(db: &TestDb, writer: Uuid, table: Table) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM keyed_rows WHERE writer_id = $1 AND kind = $2")
        .bind(writer)
        .bind(table.code())
        .fetch_one(&db.admin)
        .await
        .unwrap()
}

/// The local rows' keys of `table`.
fn local_keys(store: &Arc<RocksStore>, table: Table) -> Vec<Vec<u8>> {
    Channels::new(Arc::clone(store))
        .rows()
        .unwrap()
        .into_iter()
        .filter(|row| row.table == table)
        .map(|row| row.key)
        .collect()
}

#[tokio::test]
async fn the_first_copy_sends_every_row_once_then_only_changes() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let channels = ChannelStore::for_store(&store);
    let id = channel(&channels, "aura", 3);
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(first.domain, "channels");
    assert_eq!((first.sent, first.deleted), (first.rows, 0));
    assert_eq!(copied(&db, writer, CHANNEL_POSTS).await, 3);
    let again = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (again.sent, again.deleted),
        (0, 0),
        "nothing new, nothing sent"
    );

    channels.append_post(&id, post(4)).unwrap();
    let helper = derive_agent_id("helper");
    let member = MemberRecord {
        agent_id: helper,
        role: MemberRole::Agent,
        parent: None,
        joined_at: DateTime::from_timestamp(1_700_000_001, 0).unwrap(),
        placement: None,
    };
    channels.add_member(&id, &member).unwrap();
    let more = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (more.sent, more.deleted),
        (3, 0),
        "a post, a member, its index"
    );

    channels.remove_member(&id, &helper).unwrap();
    let less = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((less.sent, less.deleted), (0, 2));
    assert_eq!(copied(&db, writer, CHANNEL_POSTS).await, 4);
    assert_eq!(copied(&db, writer, CHANNEL_MEMBERS).await, 2);
    db.close().await;
}

#[tokio::test]
async fn an_interrupted_copy_resumes_without_repeats() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let channels = ChannelStore::for_store(&store);
    channel(&channels, "aura", 4);
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;
    let first = sync.sync_domains().await.remove(0).unwrap();

    // An earlier copy cut short: some rows never landed.
    let posts = local_keys(&store, CHANNEL_POSTS);
    let lost = vec![posts[0].clone(), posts[2].clone()];
    sqlx::query("DELETE FROM keyed_rows WHERE writer_id = $1 AND kind = $2 AND row_key = ANY($3)")
        .bind(writer)
        .bind(CHANNEL_POSTS.code())
        .bind(&lost)
        .execute(&db.admin)
        .await
        .unwrap();
    let refill = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((refill.sent, refill.deleted), (2, 0), "only what was lost");

    // Work that came while it was down goes too, and only that.
    channel(&channels, "second", 2);
    let resumed = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(resumed.sent, resumed.rows - first.rows);
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM keyed_rows WHERE writer_id = $1")
        .bind(writer)
        .fetch_one(&db.admin)
        .await
        .unwrap();
    assert_eq!(u64::try_from(total).unwrap(), resumed.rows);
    db.close().await;
}

#[tokio::test]
async fn verify_is_clean_when_matching_or_behind() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let channels = ChannelStore::for_store(&store);
    let id = channel(&channels, "aura", 2);
    let sync = syncing(&db, &store, Uuid::now_v7()).await;
    let sent = sync.sync_domains().await.remove(0).unwrap();

    let report = sync.verify_all().await;
    assert!(report.is_clean(), "{report:?}");
    let check = &report.domains[0];
    assert_eq!(check.domain, "channels");
    assert_eq!(
        (check.finding(), check.matching),
        (DomainFinding::Match, sent.rows)
    );

    channels.append_post(&id, post(3)).unwrap();
    let behind = sync.verify_all().await;
    assert_eq!(behind.domains[0].finding(), DomainFinding::Behind);
    assert_eq!(behind.domains[0].to_sync, 1);
    assert!(behind.is_clean(), "a copy behind is clean");

    sync.sync_domains().await.remove(0).unwrap();
    let caught_up = &sync.verify_all().await.domains[0];
    assert_eq!(
        (caught_up.finding(), caught_up.matching),
        (DomainFinding::Match, sent.rows + 1)
    );
    db.close().await;
}

#[tokio::test]
async fn a_tampered_post_is_a_mismatch_refuses_primary_and_a_repair_resends_it() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    channel(&ChannelStore::for_store(&store), "aura", 2);
    let sync = syncing(&db, &store, Uuid::now_v7()).await;
    sync.sync_domains().await.remove(0).unwrap();
    assert!(sync.primary_check().await.is_ok());

    let tampered = local_keys(&store, CHANNEL_POSTS).remove(1);
    sqlx::query(
        "UPDATE keyed_rows SET body = set_byte(body, 29, get_byte(body, 29) # 255) \
         WHERE kind = $1 AND row_key = $2",
    )
    .bind(CHANNEL_POSTS.code())
    .bind(&tampered)
    .execute(&db.admin)
    .await
    .unwrap();
    let report = sync.verify_all().await;
    assert!(!report.is_clean());
    let check = &report.domains[0];
    assert_eq!((check.finding(), check.bad), (DomainFinding::Bad, 1));
    let first = check.first_bad.clone().unwrap();
    assert!(first.starts_with("channel_posts/"), "{first}");
    let why = sync.primary_check().await.unwrap_err();
    assert!(why.contains("the channels copy has 1 bad row(s)"), "{why}");

    let repaired = sync.repair_domains().await.remove(0).unwrap();
    assert_eq!(repaired.sent, 1);
    assert!(sync.primary_check().await.is_ok());
    db.close().await;
}

#[tokio::test]
async fn bodies_leave_sealed_and_digests_are_keyed() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    channel(&ChannelStore::for_store(&store), "aura", 2);
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;
    sync.sync_domains().await.remove(0).unwrap();

    let stored: Vec<StoredRow> = sqlx::query_as(
        "SELECT kind, row_key, digest, body FROM keyed_rows WHERE writer_id = $1 \
         ORDER BY kind, row_key",
    )
    .bind(writer)
    .fetch_all(&db.admin)
    .await
    .unwrap();
    let local = Channels::new(Arc::clone(&store)).rows().unwrap();
    assert_eq!(stored.len(), local.len());
    let kinds: Vec<i16> = KINDS.iter().map(|table| table.code()).collect();
    assert_eq!(kinds, [7, 8, 9]);
    let cipher = store.cipher().unwrap();
    for ((kind, key, digest, body), row) in stored.iter().zip(&local) {
        assert_eq!((*kind, key), (row.table.code(), &row.key));
        assert_eq!(digest.as_slice(), cipher.digest(&row.plain).as_slice());
        assert_ne!(body, &row.plain);
        let shows = |needle: &[u8]| body.windows(needle.len()).any(|w| w == needle);
        assert!(!shows(b"marker-"), "a body says what it holds");
        assert!(!digest.windows(7).any(|w| w == b"marker-"));
    }
    assert!(
        local
            .iter()
            .any(|row| row.plain.windows(7).any(|w| w == b"marker-")),
        "the local rows do hold the markers"
    );
    db.close().await;
}
