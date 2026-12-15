use super::fake::FakeKeyring;
use super::KeyringError;
use crate::vault::{Read, SecretSlot};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tempfile::TempDir;

const SHORT: Duration = Duration::from_millis(500);

/// Wait (bounded) until `done` holds; for state another thread sets.
fn until(what: &str, done: impl Fn() -> bool) {
    let give_up = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < give_up, "timed out waiting for {what}");
        std::thread::yield_now();
    }
}

fn file(dir: &TempDir, name: &str) -> PathBuf {
    dir.path().join(name)
}

#[test]
fn a_call_past_its_limit_times_out_with_a_clear_error() {
    let (keyring, fake) = FakeKeyring::spawn(SHORT);
    fake.hold("");
    let started = Instant::now();
    let err = keyring.read("a").unwrap_err();
    assert_eq!(err, KeyringError::TimedOut { after: SHORT });
    assert!(started.elapsed() < SHORT * 4, "{:?}", started.elapsed());
    assert!(
        err.to_string().contains("did not answer within 500ms"),
        "{err}"
    );
    fake.release();
}

#[test]
fn readers_of_one_entry_share_one_read() {
    let (keyring, fake) = FakeKeyring::spawn(Duration::from_secs(10));
    fake.put("shared", "secret");
    fake.hold("shared");
    let readers: Vec<_> = (0..8)
        .map(|_| {
            let keyring = keyring.clone();
            std::thread::spawn(move || keyring.read("shared"))
        })
        .collect();
    until("every reader to wait", || {
        keyring.readers_waiting("shared") == 8
    });
    fake.release();
    for reader in readers {
        assert_eq!(reader.join().unwrap().unwrap().as_deref(), Some("secret"));
    }
    assert_eq!(fake.calls(), vec!["read shared"], "one call for all eight");
}

#[test]
fn a_stuck_keyring_fails_fast_and_a_save_given_up_on_never_lands() {
    let dir = TempDir::new().unwrap();
    let (keyring, fake) = FakeKeyring::spawn(SHORT);
    fake.hold("a");
    let stuck = {
        let keyring = keyring.clone();
        std::thread::spawn(move || keyring.read("a"))
    };
    until("the read to reach the keyring", || {
        fake.calls() == vec!["read a"]
    });

    // Queued behind the stuck read: times out, and goes to the file.
    let queued = SecretSlot::keyring(keyring.clone(), "b", file(&dir, "b"));
    queued.save("for b").unwrap();
    assert_eq!(queued.read(), Read::Found("for b".into()));

    // The read has now run past the limit: the next call fails at once.
    let started = Instant::now();
    let err = keyring.save("c", "for c").unwrap_err();
    assert!(matches!(err, KeyringError::Busy { .. }), "{err:?}");
    assert!(started.elapsed() < SHORT, "{:?}", started.elapsed());
    let busy = SecretSlot::keyring(keyring.clone(), "c", file(&dir, "c"));
    busy.save("for c").unwrap();
    assert_eq!(busy.read(), Read::Found("for c".into()));

    // The stuck read gives up at its own deadline, release or not. Joined
    // before the release: a reader thread slow to wake would otherwise
    // find the late answer already there and return it.
    assert!(matches!(
        stuck.join().unwrap(),
        Err(KeyringError::TimedOut { .. })
    ));
    fake.release();
    // Once the stuck read is done, the keyring answers again, and every
    // job queued before has been dealt with.
    until("the keyring to answer again", || keyring.read("z").is_ok());
    assert_eq!(fake.calls(), vec!["read a", "read z"], "no late save");
    assert_eq!(fake.entry("b"), None);
}

#[test]
fn a_locked_keyring_is_unavailable_not_absent() {
    let dir = TempDir::new().unwrap();
    let (keyring, fake) = FakeKeyring::spawn(SHORT);
    fake.lock_keyring();
    let slot = SecretSlot::keyring(keyring, "store-key", file(&dir, "key"));

    let err = slot.read_answered().unwrap_err();
    assert!(err.to_string().contains("locked"), "{err}");
    assert!(err.to_string().contains("aura/store-key"), "{err}");
    assert!(matches!(slot.read(), Read::Unanswered(_)));

    slot.save("kept in the file").unwrap();
    let asked = fake.calls().len();
    assert_eq!(slot.read(), Read::Found("kept in the file".into()));
    assert_eq!(
        slot.read_answered().unwrap().as_deref(),
        Some("kept in the file")
    );
    assert_eq!(fake.calls().len(), asked, "the file answered");
}

#[test]
fn a_keyring_save_removes_the_file_copy() {
    let dir = TempDir::new().unwrap();
    let (keyring, fake) = FakeKeyring::spawn(SHORT);
    let slot = SecretSlot::keyring(keyring, "k", file(&dir, "k"));
    super::super::slot::save_to_path(&file(&dir, "k"), "older").unwrap();
    slot.save("newer").unwrap();
    assert!(!file(&dir, "k").exists());
    assert_eq!(fake.entry("k").as_deref(), Some("newer"));
    assert_eq!(slot.read(), Read::Found("newer".into()));
}

#[test]
fn reads_and_saves_of_a_locked_keyring_never_unlock_it() {
    let dir = TempDir::new().unwrap();
    let (keyring, fake) = FakeKeyring::spawn(SHORT);
    fake.put("k", "in the keyring");
    fake.lock_keyring();
    let slot = SecretSlot::keyring(keyring.clone(), "k", file(&dir, "k"));
    assert!(slot.read_answered().unwrap_err().is_keyring_locked());
    assert!(matches!(slot.read(), Read::Unanswered(_)));
    assert_eq!(keyring.save("k", "other"), Err(KeyringError::Locked));
    assert_eq!(keyring.delete("k"), Err(KeyringError::Locked));
    assert!(
        !fake.calls().iter().any(|call| call == "unlock"),
        "{:?}",
        fake.calls()
    );
    assert_eq!(fake.entry("k").as_deref(), Some("in the keyring"));
}

#[test]
fn an_unlock_opens_the_keyring_for_later_reads() {
    let (keyring, fake) = FakeKeyring::spawn(SHORT);
    fake.put("k", "secret");
    fake.lock_keyring();
    assert_eq!(keyring.read("k"), Err(KeyringError::Locked));
    keyring.unlock_within(SHORT).unwrap();
    assert_eq!(keyring.read("k").unwrap().as_deref(), Some("secret"));
    assert_eq!(fake.calls(), vec!["read k", "unlock", "read k"]);
}

#[test]
fn a_dismissed_unlock_leaves_it_locked() {
    let dir = TempDir::new().unwrap();
    let (keyring, fake) = FakeKeyring::spawn(SHORT);
    fake.lock_keyring();
    fake.refuse_unlock();
    let slot = SecretSlot::keyring(keyring.clone(), "k", file(&dir, "k"));
    let err = slot.unlock_keyring().unwrap_err();
    assert!(err.is_keyring_locked(), "{err}");
    assert!(err.to_string().contains("still locked"), "{err}");
    assert_eq!(keyring.read("k"), Err(KeyringError::Locked));
}

#[test]
fn an_unlock_is_bounded_by_its_limit_and_others_fail_fast_meanwhile() {
    let (keyring, fake) = FakeKeyring::spawn(SHORT);
    fake.lock_keyring();
    fake.hold("");
    let prompt = SHORT * 2;
    let unlocking = {
        let keyring = keyring.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            (keyring.unlock_within(prompt), started.elapsed())
        })
    };
    until("the unlock to reach the keyring", || {
        fake.calls() == vec!["unlock"]
    });
    // Past the other calls' limit while the prompt is up: they fail at
    // once rather than queue behind it.
    std::thread::sleep(SHORT);
    let started = Instant::now();
    assert!(matches!(keyring.read("k"), Err(KeyringError::Busy { .. })));
    assert!(started.elapsed() < SHORT, "{:?}", started.elapsed());

    let (answer, took) = unlocking.join().unwrap();
    assert_eq!(answer, Err(KeyringError::TimedOut { after: prompt }));
    assert!(took < prompt * 3, "{took:?}");
    fake.release();
}
