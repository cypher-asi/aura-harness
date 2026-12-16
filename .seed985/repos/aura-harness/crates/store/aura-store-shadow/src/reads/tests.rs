//! [`PgReads`] with no database: every read is the local store's.

use super::*;
use aura_core_types::{Transaction, TransactionType};
use aura_store_db::WriteStore;
use aura_store_record::ReadStore;

fn local(agent: AgentId, n: u64) -> (tempfile::TempDir, Arc<RocksStore>) {
    let dir = tempfile::tempdir().unwrap();
    let cipher = Arc::new(SealCipher::new(&[7; 32]));
    let store = RocksStore::open_sealed(dir.path().join("db"), false, Some(cipher)).unwrap();
    let mut prev = None;
    for seq in 1..=n {
        let tx = Transaction::new_chained(
            agent,
            TransactionType::UserPrompt,
            format!("prompt {seq}").into_bytes(),
            prev.as_ref(),
        );
        prev = Some(tx.hash);
        let entry = RecordEntry::builder(seq, tx).build();
        store.append_entry_direct(agent, seq, &entry).unwrap();
    }
    (dir, Arc::new(store))
}

fn tenant() -> Tenant {
    Tenant {
        org_id: aura_db::Uuid::nil(),
        user_id: aura_db::Uuid::nil(),
    }
}

#[test]
fn a_store_without_a_cipher_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let plain = Arc::new(RocksStore::open(dir.path().join("db"), false).unwrap());
    assert!(matches!(
        PgReads::new(plain, CheckedHeads::default()),
        Err(ShadowError::NotSealed)
    ));
}

#[test]
fn with_nothing_checked_or_no_reader_every_scan_is_local() {
    let agent = AgentId::new([1; 32]);
    let (_dir, store) = local(agent, 5);
    let reads = PgReads::new(Arc::clone(&store), CheckedHeads::default()).unwrap();
    assert_eq!(
        reads.scan_record(agent, 1, 10).unwrap(),
        store.scan_record(agent, 1, 10).unwrap()
    );
    reads.checked().set(agent, 5);
    assert_eq!(
        reads.scan_record(agent, 0, 3).unwrap(),
        store.scan_record(agent, 1, 3).unwrap()
    );
    assert_eq!(reads.served_from_postgres(), 0);
}

#[test]
fn a_reader_that_cannot_connect_reads_locally() {
    let agent = AgentId::new([2; 32]);
    let (_dir, store) = local(agent, 4);
    let reads = PgReads::new(Arc::clone(&store), CheckedHeads::default()).unwrap();
    reads.checked().set(agent, 4);
    let outcome = reads
        .connect(tenant(), || async { Err(DbError::NotConfigured) })
        .unwrap();
    let told = outcome.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(told.is_err(), "{told:?}");
    assert_eq!(
        reads.scan_record(agent, 1, 10).unwrap(),
        store.scan_record(agent, 1, 10).unwrap()
    );
    assert_eq!(reads.served_from_postgres(), 0);
    let again = reads.connect(tenant(), || async { Err(DbError::NotConfigured) });
    assert!(matches!(again, Err(ShadowError::Task(_))), "once only");
}

/// Refuses every turn of one agent.
struct Busy(AgentId);

impl aura_store_db::WriteGate for Busy {
    fn refuse_append(&self, _agent_id: AgentId) -> Option<String> {
        None
    }

    fn refuse_turn(&self, agent_id: AgentId) -> Option<String> {
        (agent_id == self.0).then(|| "busy".to_string())
    }
}

#[test]
fn turn_refusals_are_the_local_stores() {
    let agent = AgentId::new([3; 32]);
    let (_dir, store) = local(agent, 1);
    let reads = PgReads::new(Arc::clone(&store), CheckedHeads::default()).unwrap();
    assert_eq!(reads.turn_refusal(agent), None);
    store.set_write_gate(Arc::new(Busy(agent))).unwrap();
    assert_eq!(reads.turn_refusal(agent).as_deref(), Some("busy"));
    assert_eq!(reads.turn_refusal(AgentId::new([4; 32])), None);
}
