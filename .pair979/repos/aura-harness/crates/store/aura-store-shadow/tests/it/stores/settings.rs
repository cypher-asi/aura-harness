//! The agent settings against a real local store and a throwaway Postgres.

use crate::pg::TestDb;
use crate::sync::local;
use aura_db::ensure_personal_org;
use aura_store_db::ReadStore as _;
use aura_store_shadow::stores::settings;
use aura_store_shadow::{Domain, DomainFinding, ShadowSync};
use std::sync::Arc;

#[tokio::test]
async fn the_agent_settings_are_copied_and_follow_a_delete() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let defaults = aura_core_types::UserToolDefaults::default();
    store.put_user_tool_defaults("u1", &defaults).unwrap();
    store.put_user_tool_defaults("u2", &defaults).unwrap();
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let settings: Arc<dyn Domain> = Arc::new(settings::of_store(Arc::clone(&store)));
    let sync = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant)
        .unwrap()
        .with_domains(vec![settings]);

    let sent = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((sent.domain, sent.rows, sent.sent), ("settings", 2, 2));
    assert_eq!(
        sync.verify_all().await.domains[0].finding(),
        DomainFinding::Match
    );
    store.delete_user_tool_defaults("u2").unwrap();
    let follow = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((follow.rows, follow.sent, follow.deleted), (1, 0, 1));
    let check = &sync.verify_all().await.domains[0];
    assert_eq!((check.finding(), check.matching), (DomainFinding::Match, 1));
    db.close().await;
}
