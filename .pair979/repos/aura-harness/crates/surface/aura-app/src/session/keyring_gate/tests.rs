//! The session's wait for the keyring: what it says, what it answers,
//! and that an unlock opens the store with the UI's events intact.

use super::*;
use crate::local_store::{try_open, KeySource, StoreOpening};
use aura_auth::testing::FakeKeychain;
use aura_core_types::{AgentId, Hash, RecordEntry, Transaction, TransactionType};
use aura_store_db::{ReadStore, WriteStore};
use std::time::Duration;
use tempfile::TempDir;

const ENTRY: &str = "store-key:gate";
const PAYLOAD: &[u8] = b"kept across the lock";

/// A sealed store holding one record entry, its key in a fake keychain
/// that is now locked, and the store waiting for the unlock.
struct LockedFixture {
    _dir: TempDir,
    keychain: FakeKeychain,
    agent: AgentId,
    locked: LockedStore,
}

fn keys(dir: &TempDir, keychain: &FakeKeychain) -> KeySource {
    KeySource::Keychain {
        secret: keychain.secret(ENTRY, dir.path().join(".aura-store-key")),
        label: "the fake keychain".to_string(),
    }
}

fn locked_fixture() -> LockedFixture {
    let dir = TempDir::new().unwrap();
    let keychain = FakeKeychain::new();
    let db = dir.path().join("db");
    let StoreOpening::Open(store) = try_open(dir.path(), &db, keys(&dir, &keychain)).unwrap()
    else {
        panic!("an unlocked keychain opens");
    };
    let agent = AgentId::generate();
    let tx = Transaction::new(
        Hash::from_content(PAYLOAD),
        agent,
        1_000,
        TransactionType::UserPrompt,
        bytes::Bytes::from_static(PAYLOAD),
    );
    let entry = RecordEntry::builder(1, tx).build();
    store.append_entry_direct(agent, 1, &entry).unwrap();
    drop(store);
    keychain.lock();
    let StoreOpening::Locked(locked) = try_open(dir.path(), &db, keys(&dir, &keychain)).unwrap()
    else {
        panic!("a locked keychain waits");
    };
    LockedFixture {
        _dir: dir,
        keychain,
        agent,
        locked,
    }
}

/// The text of a system line or a warning.
fn said(command: &UiCommand) -> Option<String> {
    match command {
        UiCommand::ShowWarning(text) | UiCommand::ShowError(text) => Some(text.clone()),
        UiCommand::ShowMessage(data) => Some(data.content.clone()),
        _ => None,
    }
}

fn drain(commands: &mut mpsc::Receiver<UiCommand>) -> Vec<UiCommand> {
    std::iter::from_fn(|| commands.try_recv().ok()).collect()
}

fn message() -> UiEvent {
    UiEvent::UserMessage {
        agent_id: "a".into(),
        text: "hello".into(),
        shown: true,
        attachments: Vec::new(),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn it_says_the_keyring_is_locked_and_an_unlock_opens_the_store() {
    let f = locked_fixture();
    let (event_tx, mut events) = mpsc::channel(8);
    let (command_tx, mut commands) = mpsc::channel(64);
    let calls_before = f.keychain.calls().len();
    event_tx.send(message()).await.unwrap();
    event_tx.send(UiEvent::UnlockKeyring).await.unwrap();
    event_tx.send(UiEvent::RefreshAgents).await.unwrap();

    let quit = CancellationToken::new();
    let store = tokio::time::timeout(
        Duration::from_secs(30),
        wait_for_unlock(&f.locked, &mut events, &command_tx, &quit),
    )
    .await
    .expect("the gate answered")
    .expect("the unlock opened the store");

    let entry = store.get_record_entry(f.agent, 1).unwrap();
    assert_eq!(entry.tx.payload.as_ref(), PAYLOAD);
    let after_lock = f.keychain.calls()[calls_before..].to_vec();
    assert_eq!(
        after_lock.iter().filter(|c| *c == "unlock").count(),
        1,
        "{after_lock:?}"
    );
    assert!(
        !after_lock.iter().any(|c| c.starts_with("save ")),
        "no new key: {after_lock:?}"
    );
    assert!(
        matches!(events.try_recv(), Ok(UiEvent::RefreshAgents)),
        "events after the unlock stay for the session"
    );

    assert_told_locked_then_unlocked(&drain(&mut commands));
}

/// The locked notice and status, the answer to a message, and the
/// unlock, among the commands `sent`.
fn assert_told_locked_then_unlocked(sent: &[UiCommand]) {
    let lines: Vec<String> = sent.iter().filter_map(said).collect();
    assert!(
        lines[0].starts_with("Keyring: The OS keyring is locked")
            && lines[0].contains("/unlock-keyring"),
        "{lines:?}"
    );
    assert!(
        sent.iter()
            .any(|c| matches!(c, UiCommand::SetStatus(s) if s.contains("Keyring locked"))),
        "{sent:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("Run /unlock-keyring first")),
        "a message is answered: {lines:?}"
    );
    assert!(
        lines.iter().any(|l| l.starts_with("Keyring: Unlocked")),
        "{lines:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_unlock_keeps_waiting() {
    let f = locked_fixture();
    f.keychain.refuse_unlock();
    let (event_tx, mut events) = mpsc::channel(8);
    let (command_tx, mut commands) = mpsc::channel(64);
    event_tx.send(UiEvent::UnlockKeyring).await.unwrap();
    event_tx.send(UiEvent::Quit).await.unwrap();

    let quit = CancellationToken::new();
    let opened = wait_for_unlock(&f.locked, &mut events, &command_tx, &quit).await;
    assert!(opened.is_none(), "still locked, then quit");
    let lines: Vec<String> = drain(&mut commands).iter().filter_map(said).collect();
    assert!(
        lines.iter().any(|l| l.starts_with("Keyring: Still locked")),
        "{lines:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_power_stop_while_locked_stops_at_once() {
    let f = locked_fixture();
    let (event_tx, mut events) = mpsc::channel(8);
    let (command_tx, mut commands) = mpsc::channel(64);
    event_tx
        .send(UiEvent::PowerStop(PowerStop::Shutdown))
        .await
        .unwrap();
    let quit = CancellationToken::new();
    assert!(wait_for_unlock(&f.locked, &mut events, &command_tx, &quit)
        .await
        .is_none());
    assert!(drain(&mut commands).iter().any(|c| matches!(
        c,
        UiCommand::PowerProgress(PowerProgress {
            stage: StopStage::Stopped {
                check: BuildCheck::Skipped,
                ..
            },
            ..
        })
    )));
    assert!(!f.keychain.calls().iter().any(|c| c == "unlock"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn finishing_a_session_still_locked_ends_the_wait_promptly() {
    let f = locked_fixture();
    let (_event_tx, events) = mpsc::channel(8);
    let (commands, _command_rx) = mpsc::channel(64);
    let session = Deferred {
        args: SessionOptions::default(),
        requested_mode: None,
        events,
        commands,
    };
    let task = spawn(f.locked.clone(), session);
    tokio::time::timeout(Duration::from_secs(5), task.finish())
        .await
        .expect("finished promptly")
        .unwrap();
    assert!(!f.keychain.calls().iter().any(|c| c == "unlock"));
}
