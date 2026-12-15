//! The sessions domain without a database: manifests, the listing, the
//! limits and the cache.

use super::listing::{list, rel_path};
use super::stored::{blob_hash, read_piece, read_stored, BlobRef, Stored};
use super::*;
use crate::domains::blobs::MAX_CHUNK;
use std::fs::{self, File};
use std::time::Duration;

const AGENT: &str = "aa00000000000000000000000000000000000000000000000000000000000001";

/// Small limits: 16 bytes in a row, pieces of 64, blobs up to 256.
const SMALL: Limits = Limits {
    inline_max: 16,
    chunk: 64,
    file_max: 256,
};

fn cipher() -> Arc<SealCipher> {
    Arc::new(SealCipher::new(&[7; 32]))
}

fn sessions(dir: &Path, limits: Limits) -> Sessions {
    Sessions {
        data_dir: dir.to_path_buf(),
        cipher: Some(cipher()),
        limits,
        cache: Mutex::default(),
    }
}

fn write(dir: &Path, rel: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, bytes).unwrap();
    path
}

fn stored_of(bytes: &[u8], limits: Limits) -> Stored {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "f", bytes);
    read_stored(&cipher(), &path, "f", limits).unwrap()
}

#[test]
fn every_manifest_round_trips_and_a_bad_one_is_refused() {
    let blob = BlobRef {
        hash: [1; 32],
        len: 65,
        chunk: 64,
        pieces: vec![[2; 32], [3; 32]],
    };
    for stored in [
        Stored::Inline(b"{}".to_vec()),
        Stored::Inline(Vec::new()),
        Stored::Blob(blob.clone()),
        Stored::File {
            hash: [4; 32],
            len: 1 << 40,
            path: format!("sessions/{AGENT}/1.json"),
        },
    ] {
        assert_eq!(Stored::decode(&stored.encode()).unwrap(), stored);
    }
    assert!(Stored::decode(&[]).is_err());
    assert!(Stored::decode(&[9, 1, 2]).is_err(), "an unknown tag");
    let mut short = Stored::Blob(blob).encode();
    short.truncate(short.len() - 32);
    assert!(Stored::decode(&short).is_err(), "a piece missing");
}

#[test]
fn the_listing_finds_checkpoints_the_pointer_and_notes_only() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    write(d, &format!("sessions/{AGENT}/1700.json"), b"{}");
    write(d, &format!("sessions/{AGENT}/current"), b"1700");
    write(d, &format!("sessions/{AGENT}/notes.jsonl"), b"{}\n");
    write(d, &format!("sessions/{AGENT}/1700.json.tmp"), b"half");
    write(d, &format!("sessions/{AGENT}/0170.json"), b"{}");
    write(d, &format!("sessions/{AGENT}/stray.txt"), b"x");
    write(d, "sessions/not-an-agent/1.json", b"{}");
    write(
        d,
        &format!("sessions/{}/1.json", AGENT.to_uppercase()),
        b"{}",
    );
    fs::create_dir_all(d.join(format!("sessions/{AGENT}/9.json"))).unwrap();

    let found: Vec<(Table, String)> = list(d)
        .unwrap()
        .into_iter()
        .map(|f| (f.table, f.key))
        .collect();
    assert_eq!(
        found,
        [
            (SESSION_CHECKPOINTS, format!("{AGENT}/1700")),
            (SESSION_CHECKPOINTS, format!("{AGENT}/current")),
            (CHAT_NOTES, AGENT.to_string()),
        ]
    );
    for file in list(d).unwrap() {
        assert_eq!(rel_path(file.table, &file.key).unwrap(), file.rel);
    }
    assert_eq!(rel_path(SESSION_CHECKPOINTS, &format!("{AGENT}/017")), None);
    assert_eq!(
        rel_path(crate::domains::stores::registry::AGENTS, AGENT),
        None
    );
}

#[test]
fn no_sessions_folder_is_no_rows() {
    let dir = tempfile::tempdir().unwrap();
    assert!(list(dir.path()).unwrap().is_empty());
    assert!(sessions(dir.path(), SMALL).rows().unwrap().is_empty());
}

#[test]
fn a_value_is_inline_a_blob_or_a_file_by_its_size() {
    assert!(matches!(stored_of(&[b'a'; 16], SMALL), Stored::Inline(b) if b.len() == 16));
    assert!(matches!(stored_of(&[b'a'; 17], SMALL), Stored::Blob(b) if b.len == 17));
    assert!(matches!(stored_of(&[b'a'; 256], SMALL), Stored::Blob(b) if b.len == 256));
    let Stored::File { len, path, .. } = stored_of(&[b'a'; 257], SMALL) else {
        panic!("over the blob limit stays a file");
    };
    assert_eq!((len, path.as_str()), (257, "f"));
}

#[test]
fn a_blob_has_one_piece_per_chunk_rounded_up_and_its_hash_names_them() {
    for (len, pieces) in [(17, 1), (64, 1), (65, 2), (128, 2), (129, 3)] {
        let bytes: Vec<u8> = (0..len)
            .map(|i: u32| u8::try_from(i % 251).unwrap())
            .collect();
        let Stored::Blob(blob) = stored_of(&bytes, SMALL) else {
            panic!("{len} bytes is a blob");
        };
        assert_eq!(blob.pieces.len(), pieces, "{len} bytes");
        assert_eq!(blob.hash, blob_hash(&cipher(), blob.len, &blob.pieces));
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "f", &bytes);
        for (index, digest) in blob.pieces.iter().enumerate() {
            let piece = read_piece(&path, blob.chunk, index).unwrap();
            assert_eq!(cipher().digest(&piece), *digest);
        }
    }
    let one = stored_of(&[b'a'; 100], SMALL);
    let other = stored_of(&[b'b'; 100], SMALL);
    assert_ne!(one, other, "other content, another hash");
}

#[test]
fn the_real_cutoff_is_50_mb() {
    const MB: u64 = 1024 * 1024;
    let dir = tempfile::tempdir().unwrap();
    for (len, is_file) in [(50 * MB, false), (50 * MB + 1, true)] {
        let path = dir.path().join(format!("{len}"));
        File::create(&path).unwrap().set_len(len).unwrap();
        let stored = read_stored(&cipher(), &path, "f", Limits::DEFAULT).unwrap();
        match stored {
            Stored::Blob(blob) => {
                assert!(!is_file, "{len}");
                assert_eq!(blob.pieces.len(), 7, "8 MB pieces");
            }
            Stored::File { len: kept, .. } => {
                assert!(is_file, "{len}");
                assert_eq!(kept, len);
            }
            Stored::Inline(_) => panic!("{len} bytes inline"),
        }
    }
}

#[test]
fn a_file_is_hashed_again_only_when_its_length_or_time_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        &format!("sessions/{AGENT}/1.json"),
        &[b'a'; 100],
    );
    let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(when)
        .unwrap();
    let domain = sessions(dir.path(), SMALL);
    let first = domain.rows().unwrap();

    fs::write(&path, [b'b'; 100]).unwrap();
    let file = File::options().write(true).open(&path).unwrap();
    file.set_modified(when).unwrap();
    assert_eq!(
        domain.rows().unwrap(),
        first,
        "same length and time: cached"
    );

    file.set_modified(when + Duration::from_secs(1)).unwrap();
    let second = domain.rows().unwrap();
    assert_ne!(second, first, "a new time: hashed again");
    assert_eq!(second, sessions(dir.path(), SMALL).rows().unwrap());
}

#[test]
fn a_rows_blob_is_found_by_its_key_and_an_inline_row_has_none() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        &format!("sessions/{AGENT}/1.json"),
        &[b'a'; 100],
    );
    write(dir.path(), &format!("sessions/{AGENT}/current"), b"1");
    let domain = sessions(dir.path(), SMALL);
    let rows = domain.rows().unwrap();
    assert_eq!(rows.len(), 2);
    let blob = domain
        .blob_of(rows[0].table, &rows[0].key, &rows[0].plain)
        .unwrap();
    assert_eq!(
        blob.path,
        dir.path().join(format!("sessions/{AGENT}/1.json"))
    );
    assert_eq!((blob.len, blob.pieces.len()), (100, 2));
    assert_eq!(
        domain.blob_of(rows[1].table, &rows[1].key, &rows[1].plain),
        None
    );
    assert_eq!(
        Stored::decode(&rows[1].plain).unwrap(),
        Stored::Inline(b"1".to_vec())
    );
}

#[test]
fn bad_limits_are_refused() {
    assert!(Limits::DEFAULT.is_valid());
    assert!(SMALL.is_valid());
    for bad in [
        Limits { chunk: 16, ..SMALL },
        Limits {
            file_max: 63,
            ..SMALL
        },
        Limits {
            chunk: MAX_CHUNK + 1,
            ..Limits::DEFAULT
        },
    ] {
        assert!(!bad.is_valid(), "{bad:?}");
    }
}
