//! The spend ledgers against a throwaway Postgres: each job copied, a
//! changed cost sent again, and verified.

use crate::pg::TestDb;
use crate::sync::local;
use aura_db::ensure_personal_org;
use aura_store_shadow::stores::spend::{Spend, LEDGERS};
use aura_store_shadow::{Domain, DomainFinding, ShadowSync};
use std::path::Path;
use std::sync::Arc;

fn write_ledger(data_dir: &Path, jobs: &serde_json::Value) {
    let folder = data_dir.join("integrations");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(LEDGERS[0].1), serde_json::to_vec(jobs).unwrap()).unwrap();
}

#[tokio::test]
async fn each_job_is_copied_and_a_new_cost_is_sent_again() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    write_ledger(
        dir.path(),
        &serde_json::json!([
            { "job_id": "j1", "agent": "a", "estimate": 4.0 },
            { "job_id": "j2", "agent": "b", "estimate": 9.0 },
        ]),
    );
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let spend: Arc<dyn Domain> = Arc::new(Spend::in_data_dir(dir.path()));
    let sync = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant)
        .unwrap()
        .with_domains(vec![spend]);

    let sent = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((sent.domain, sent.rows, sent.sent), ("spend", 2, 2));
    assert_eq!(
        sync.verify_all().await.domains[0].finding(),
        DomainFinding::Match
    );
    write_ledger(
        dir.path(),
        &serde_json::json!([
            { "job_id": "j1", "agent": "a", "estimate": 4.0, "cost": 5.5 },
            { "job_id": "j2", "agent": "b", "estimate": 9.0 },
        ]),
    );
    let follow = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((follow.rows, follow.sent, follow.deleted), (2, 1, 0));
    db.close().await;
}
