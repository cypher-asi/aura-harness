//! Opening rows read from Postgres back into the entries the local store
//! holds, or saying why they aren't them.

use aura_core_types::RecordEntry;
use aura_db::RecordRow;
use aura_store_db::SealCipher;

/// Most rows one read asks Postgres for; the rest come from the local
/// store.
pub(crate) const MAX_ROWS: u32 = 1_000;

/// How many rows to ask for: from `from` up to `limit` entries, no
/// further than `checked`, at most [`MAX_ROWS`]. `0` when `from` is past
/// `checked` or `limit` is `0`.
pub(crate) fn rows_wanted(from: u64, checked: u64, limit: usize) -> u32 {
    if limit == 0 || from > checked {
        return 0;
    }
    let span = u64::try_from(limit).unwrap_or(u64::MAX);
    let to = checked.min(from.saturating_add(span - 1));
    u32::try_from(to - from + 1).map_or(MAX_ROWS, |n| n.min(MAX_ROWS))
}

/// `rows` as entries: exactly `want` of them, seqs running on from
/// `from`, each body opening with `cipher` to an entry with the row's
/// seq and hash.
///
/// # Errors
/// What is wrong with the first row that isn't right.
pub(crate) fn open_all(
    cipher: &SealCipher,
    from: u64,
    want: u32,
    rows: &[RecordRow],
) -> Result<Vec<RecordEntry>, String> {
    if rows.len() != usize::try_from(want).unwrap_or(usize::MAX) {
        return Err(format!(
            "asked for {want} rows from {from}, got {}",
            rows.len()
        ));
    }
    let mut entries = Vec::with_capacity(rows.len());
    for (row, seq) in rows.iter().zip(from..) {
        entries.push(open(cipher, seq, row)?);
    }
    Ok(entries)
}

fn open(cipher: &SealCipher, seq: u64, row: &RecordRow) -> Result<RecordEntry, String> {
    if row.seq != seq {
        return Err(format!("expected entry {seq}, got {}", row.seq));
    }
    let plain = cipher
        .open(&row.body)
        .map_err(|e| format!("entry {seq} doesn't open: {e}"))?;
    let entry: RecordEntry =
        serde_json::from_slice(&plain).map_err(|e| format!("entry {seq} doesn't decode: {e}"))?;
    if entry.seq != seq || entry.tx.hash.as_bytes() != row.tx_hash.as_slice() {
        return Err(format!("entry {seq} isn't the row it was stored as"));
    }
    Ok(entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_core_types::{AgentId, Transaction, TransactionType};

    fn cipher() -> SealCipher {
        SealCipher::new(&[3; 32])
    }

    fn row(seq: u64) -> (RecordEntry, RecordRow) {
        let agent = AgentId::new([1; 32]);
        let tx = Transaction::new_chained(agent, TransactionType::UserPrompt, vec![1], None);
        let entry = RecordEntry::builder(seq, tx).build();
        let body = cipher().seal(&serde_json::to_vec(&entry).unwrap()).unwrap();
        let row = RecordRow {
            seq,
            tx_hash: entry.tx.hash.as_bytes().to_vec(),
            prev_hash: None,
            kind: 1,
            body,
        };
        (entry, row)
    }

    #[test]
    fn rows_wanted_stops_at_the_checked_head_the_limit_and_the_cap() {
        for (from, checked, limit, want) in [
            (1, 10, 5, 5),
            (1, 3, 5, 3),
            (3, 3, 5, 1),
            (4, 3, 5, 0),
            (1, 10, 0, 0),
            (1, 5_000, 4_000, MAX_ROWS),
            (1, u64::MAX, usize::MAX, MAX_ROWS),
        ] {
            assert_eq!(
                rows_wanted(from, checked, limit),
                want,
                "{from} {checked} {limit}"
            );
        }
    }

    #[test]
    fn good_rows_open_to_their_entries() {
        let (pairs, rows): (Vec<_>, Vec<_>) = (4..=6).map(row).unzip();
        assert_eq!(open_all(&cipher(), 4, 3, &rows).unwrap(), pairs);
    }

    #[test]
    fn a_short_gapped_tampered_or_mislabelled_read_is_refused() {
        let rows: Vec<RecordRow> = (1..=3).map(|seq| row(seq).1).collect();
        assert!(open_all(&cipher(), 1, 4, &rows).is_err(), "short");
        let gapped = [rows[0].clone(), rows[2].clone()];
        assert!(open_all(&cipher(), 1, 2, &gapped).is_err(), "gap");
        let mut tampered = rows.clone();
        tampered[1].body[20] ^= 1;
        assert!(open_all(&cipher(), 1, 3, &tampered).is_err(), "tampered");
        let mut relabelled = rows.clone();
        relabelled[2].tx_hash = vec![0; 32];
        assert!(open_all(&cipher(), 1, 3, &relabelled).is_err(), "hash");
        let foreign = SealCipher::new(&[4; 32]);
        assert!(open_all(&foreign, 1, 3, &rows).is_err(), "another key");
    }
}
