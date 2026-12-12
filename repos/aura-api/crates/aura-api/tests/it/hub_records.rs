//! A cloud hub's record copy through aura-api: the hub's client sends
//! sealed rows under its hub token, and aura-api keeps aura-db's rules.

use crate::hub_client::granted_hub;
use aura_hub_client::records::{ops, Ask, Chunk, Keyed, Row, TableSync};
use aura_hub_client::HubApiError;

fn agent() -> String {
    "ab".repeat(32)
}

fn row(seq: u64, prev: Option<u8>) -> Row {
    Row {
        seq,
        tx_hash: vec![u8::try_from(seq).unwrap(); 32],
        prev_hash: prev.map(|p| vec![p; 32]),
        kind: 1,
        body: vec![9; 8],
    }
}

fn code_of(error: &HubApiError) -> &str {
    match error {
        HubApiError::Refused { code, .. } => code,
        _ => "",
    }
}

/// `extra` for [`agent`].
fn at(extra: Ask) -> Ask {
    Ask {
        agent: Some(agent()),
        ..extra
    }
}

fn appending(rows: Vec<Row>) -> Ask {
    at(Ask {
        rows,
        ..Ask::default()
    })
}

/// A granted hub holding the lease on [`agent`], its record at entry 2.
async fn two_entries() -> aura_hub_client::HubApi {
    let hub = granted_hub().await;
    hub.records(ops::LEASE, &at(Ask::default())).await.unwrap();
    let appended = hub
        .records(ops::APPEND, &appending(vec![row(1, None), row(2, Some(1))]))
        .await
        .unwrap();
    assert_eq!(appended.head.unwrap().seq, 2);
    hub
}

#[tokio::test]
async fn a_record_is_appended_under_a_lease_and_read_back_in_order() {
    let hub = granted_hub().await;
    let refused = hub
        .records(ops::APPEND, &appending(vec![row(1, None)]))
        .await
        .unwrap_err();
    assert_eq!(code_of(&refused), "NOT_WRITER", "{refused}");
    let hub = two_entries().await;
    let read = hub
        .records(
            ops::SCAN,
            &at(Ask {
                from: Some(1),
                ..Ask::default()
            }),
        )
        .await
        .unwrap();
    assert_eq!(read.rows, vec![row(1, None), row(2, Some(1))]);
    let heads = hub.records(ops::HEADS, &Ask::default()).await.unwrap();
    assert_eq!(heads.heads.len(), 1);
    assert_eq!(heads.heads[0].seq, 2);
}

#[tokio::test]
async fn a_gap_or_another_entry_at_a_seq_is_refused_by_name() {
    let hub = two_entries().await;
    let gap = hub
        .records(ops::APPEND, &appending(vec![row(4, Some(3))]))
        .await
        .unwrap_err();
    assert_eq!(code_of(&gap), "OUT_OF_ORDER", "{gap}");
    let mut other = row(2, Some(1));
    other.tx_hash = vec![7; 32];
    let split = hub
        .records(ops::APPEND, &appending(vec![other]))
        .await
        .unwrap_err();
    assert_eq!(code_of(&split), "SPLIT_BRAIN", "{split}");
    if let HubApiError::Refused { detail, .. } = &split {
        assert_eq!(detail["seq"], 2);
    }
}

fn table(code: i16) -> Ask {
    Ask {
        code: Some(code),
        ..Ask::default()
    }
}

#[tokio::test]
async fn keyed_rows_are_put_and_read_by_table() {
    let hub = granted_hub().await;
    let keyed = Keyed {
        key: b"k1".to_vec(),
        digest: vec![1; 32],
        body: vec![2; 4],
    };
    let sync = Ask {
        sync: vec![
            TableSync {
                code: 1,
                put: vec![keyed.clone()],
                delete: Vec::new(),
            },
            TableSync {
                code: 2,
                put: vec![keyed.clone()],
                delete: Vec::new(),
            },
        ],
        ..Ask::default()
    };
    hub.records(ops::KEYED_SYNC, &sync).await.unwrap();
    let into_own = Ask {
        sync: vec![TableSync {
            code: 53,
            put: vec![keyed.clone()],
            delete: Vec::new(),
        }],
        ..Ask::default()
    };
    let refused = hub.records(ops::KEYED_SYNC, &into_own).await.unwrap_err();
    assert_eq!(code_of(&refused), "INVALID_REQUEST", "{refused}");
    for code in [1, 2] {
        let rows = hub.records(ops::KEYED_ROWS, &table(code)).await.unwrap();
        assert_eq!(rows.keyed, vec![keyed.clone()], "table {code}");
    }
    let digests = hub.records(ops::KEYED_DIGESTS, &table(1)).await.unwrap();
    assert_eq!(digests.digests[0].key, b"k1");
    for own in [52, 53] {
        let refused = hub.records(ops::KEYED_ROWS, &table(own)).await.unwrap_err();
        assert_eq!(code_of(&refused), "INVALID_REQUEST", "{own}: {refused}");
    }
}

#[tokio::test]
async fn blob_chunks_are_kept_listed_read_and_deleted() {
    let hub = granted_hub().await;
    let chunk = Chunk {
        hash: vec![3; 32],
        chunk: 0,
        digest: vec![4; 32],
        body: vec![5; 16],
    };
    let put = Ask {
        blob: Some(chunk.clone()),
        ..table(1)
    };
    hub.records(ops::BLOB_PUT, &put).await.unwrap();
    let ids = hub.records(ops::BLOB_IDS, &table(1)).await.unwrap();
    assert_eq!(ids.chunks[0].digest, chunk.digest);
    let body = hub.records(ops::BLOB_BODY, &put).await.unwrap();
    assert_eq!(body.body, Some(chunk.body));
    let delete = Ask {
        hashes: vec![chunk.hash],
        ..table(1)
    };
    hub.records(ops::BLOB_DELETE, &delete).await.unwrap();
    let ids = hub.records(ops::BLOB_IDS, &table(1)).await.unwrap();
    assert!(ids.chunks.is_empty());
}
