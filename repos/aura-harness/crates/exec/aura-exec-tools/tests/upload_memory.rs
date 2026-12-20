//! Memory an uploaded file costs the app: none to speak of, whatever its
//! size. Files have no size limit (the user's decision; see
//! `aura_core_types::attachments`), which is only safe while a file is
//! moved a step at a time and never held whole. Peak heap bytes come from
//! dhat's heap profiler, so the budget below is exact and deterministic.
//!
//! The default test moves 64 MiB. The one for a file of a few hundred MB
//! runs with
//! `cargo test -p aura-exec-tools --test upload_memory -- --ignored --nocapture`;
//! `AURA_UPLOAD_MEMORY_MIB` sets its size (default `300`).
//!
//! It has a test binary of its own because it swaps the global allocator.

// A test binary: a failed step is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use aura_core_types::attachments::{AttachmentKind, AttachmentRef};
use aura_exec_tools::uploads::{place_file_in_workspace, NewAttachment, UploadData, UploadStore};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Mutex;

#[global_allocator]
static ALLOCATOR: dhat::Alloc = dhat::Alloc;

/// One heap profiler may run at a time, so the tests take turns.
static SERIAL: Mutex<()> = Mutex::new(());

const MIB: usize = 1024 * 1024;

/// The most heap moving a file may add at its peak, whatever the file's
/// size: a copy holds one 1 MiB step, and the rest is the runtime's.
const BUDGET: usize = 8 * MIB;

fn hex(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Write `bytes` bytes of a pattern to `path`, a MiB at a time, and
/// return their SHA-256.
fn write_pattern(path: &Path, bytes: usize) -> String {
    let mut file = std::fs::File::create(path).unwrap();
    let mut hasher = Sha256::new();
    let mut written = 0;
    let mut step = vec![0_u8; MIB];
    while written < bytes {
        let len = MIB.min(bytes - written);
        for (i, byte) in step[..len].iter_mut().enumerate() {
            *byte = u8::try_from((written + i) % 251).unwrap();
        }
        file.write_all(&step[..len]).unwrap();
        hasher.update(&step[..len]);
        written += len;
    }
    file.flush().unwrap();
    hex(&hasher.finalize())
}

/// The SHA-256 of the file at `path`, read a MiB at a time.
fn sha256_of(path: &Path) -> String {
    let mut file = std::fs::File::open(path).unwrap();
    let mut hasher = Sha256::new();
    let mut step = vec![0_u8; MIB];
    loop {
        let read = file.read(&mut step).unwrap();
        if read == 0 {
            return hex(&hasher.finalize());
        }
        hasher.update(&step[..read]);
    }
}

/// What a user's attached file goes through on this computer: staged in
/// the upload store from where it is, found there, and put in the
/// agent's workspace.
async fn deliver(
    store: &UploadStore,
    source: &Path,
    bytes: u64,
    workspace: &Path,
) -> AttachmentRef {
    let new = NewAttachment {
        name: "data set.bin",
        media_type: "application/octet-stream",
        kind: AttachmentKind::File,
        label: 1,
        data: UploadData::File {
            path: source,
            bytes,
        },
    };
    let reference = store.stage_all(7, &[new]).await.unwrap().remove(0);
    let kept = store.ensure_local(&reference).await.unwrap();
    place_file_in_workspace(workspace, &reference, &kept)
        .await
        .unwrap();
    // A forward checks the copy again before it passes it on.
    store.ensure_durable(&reference).await.unwrap();
    reference
}

/// Deliver a file of `mib` MiB (and a bit) and check it arrived intact
/// and cost no more than [`BUDGET`] of heap at its peak.
fn delivers_within_budget(mib: usize) {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.bin");
    // Not a whole number of copy steps.
    let bytes = mib * MIB + 12_345;
    let digest = write_pattern(&source, bytes);
    let store = UploadStore::new(dir.path().join("uploads"));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    let profiler = dhat::Profiler::builder().testing().build();
    let reference = runtime.block_on(deliver(&store, &source, bytes as u64, workspace.path()));
    let peak = dhat::HeapStats::get().max_bytes;
    drop(profiler);

    assert_eq!(reference.bytes, bytes as u64);
    let placed = workspace.path().join(reference.workspace_path());
    assert_eq!(sha256_of(&placed), digest, "it reaches the agent intact");
    assert_eq!(sha256_of(&source), digest, "the original is untouched");
    println!(
        "{mib} MiB file: peak heap {} KiB while it was staged and placed",
        peak / 1024
    );
    assert!(
        peak < BUDGET,
        "moving a {mib} MiB file peaked at {peak} bytes of heap, over the {BUDGET} it may cost"
    );
}

#[test]
fn a_64_mib_file_is_delivered_without_being_held_in_memory() {
    delivers_within_budget(64);
}

#[test]
#[ignore = "writes a few hundred MB three times; run it by hand for the numbers"]
fn a_file_of_a_few_hundred_mb_is_delivered_without_being_held_in_memory() {
    let mib = std::env::var("AURA_UPLOAD_MEMORY_MIB")
        .ok()
        .and_then(|mib| mib.parse().ok())
        .unwrap_or(300);
    delivers_within_budget(mib);
}
