use super::*;
use tempfile::{tempdir, TempDir};

struct Hub {
    root: TempDir,
    mode: HubMode,
}

impl Hub {
    fn open(&self) -> Peer {
        Peer::open(self.root.path(), self.mode).unwrap()
    }

    fn acquire(&self) -> Result<Option<Peer>, Error> {
        acquire(self.root.path(), self.mode)
    }

    fn run(&self) -> Status {
        self.acquire().unwrap().expect("paired dispatcher").status()
    }
}

fn paired() -> (Hub, Hub) {
    let desktop = Hub {
        root: tempdir().unwrap(),
        mode: HubMode::Local,
    };
    let cloud = Hub {
        root: tempdir().unwrap(),
        mode: HubMode::Cloud,
    };
    pair(desktop.root.path(), cloud.root.path()).unwrap();
    (desktop, cloud)
}

#[test]
fn ownership_is_off_by_default_for_both_modes() {
    let root = tempdir().unwrap();
    for mode in [HubMode::Local, HubMode::Cloud] {
        assert!(acquire(root.path(), mode).unwrap().is_none());
        assert!(Peer::open(root.path(), mode).is_err());
    }
    assert!(!root.path().join(DIRECTORY).exists());
}

#[test]
fn duplicate_dispatch_is_blocked_during_and_after_a_run() {
    let (desktop, cloud) = paired();
    let dispatcher = desktop.acquire().unwrap().unwrap();
    let run = dispatcher.status();
    assert!(run.uncertain);
    assert!(matches!(desktop.acquire(), Err(Error::Locked(_))));
    assert!(matches!(cloud.acquire(), Err(Error::Refused(_))));
    drop(dispatcher);

    assert!(matches!(desktop.acquire(), Err(Error::Refused(_))));
    assert_eq!(desktop.open().status(), run);
    assert!(desktop.open().depart(run, [1; 32]).is_err());
    assert!(pair(desktop.root.path(), cloud.root.path()).is_err());
    assert_eq!(desktop.open().status(), run);
}

/// A child forked by another thread holds a copy of every descriptor until
/// it execs; `try_clone` shares the open file description the same way.
#[test]
fn lock_is_released_while_an_inherited_handle_is_still_open() {
    let (desktop, _) = paired();
    let peer = desktop.open();
    let inherited = peer._lock.0.try_clone().unwrap();
    drop(peer);
    assert!(Peer::open(desktop.root.path(), desktop.mode).is_ok());
    drop(inherited);
}

#[test]
fn reconciliation_only_clears_the_exact_outstanding_run() {
    let (desktop, _) = paired();
    let initial = desktop.open().status();
    assert!(desktop.open().confirm_reconciled(initial).is_err());
    let first = desktop.run();
    assert_ne!(first.revision, initial.revision);
    desktop.open().confirm_reconciled(first).unwrap();
    let clean = desktop.open().status();
    assert!(!clean.uncertain);
    assert_eq!(clean.generation, initial.generation);
    assert_ne!(clean.revision, first.revision);
    assert!(desktop.open().depart(initial, [1; 32]).is_err());

    let second = desktop.run();
    assert_ne!(second.revision, first.revision);
    assert!(desktop.open().confirm_reconciled(first).is_err());
    assert_eq!(desktop.open().status(), second);
    assert!(desktop.acquire().is_err());
    desktop.open().confirm_reconciled(second).unwrap();
}

#[test]
fn lost_depart_response_can_be_retried_without_reopening_dispatch() {
    let (desktop, cloud) = paired();
    let initial = desktop.open().status();
    let checkpoint = [1; 32];
    let original = desktop.open().depart(initial, checkpoint).unwrap();
    let fenced = desktop.open().status();
    assert_eq!(fenced.generation, 1);
    assert!(desktop.acquire().is_err());
    assert!(cloud.acquire().is_err());
    assert!(desktop.open().depart(initial, [2; 32]).is_err());

    let retry = desktop.open().depart(initial, checkpoint).unwrap();
    assert_eq!(retry.generation, original.generation);
    assert_eq!(retry.checkpoint, original.checkpoint);
    assert_eq!(retry.proof, original.proof);
    assert_eq!(desktop.open().status(), fenced);
    cloud.open().accept(&retry, checkpoint).unwrap();
    assert_eq!(cloud.run().generation, 1);
    assert!(desktop.acquire().is_err());
}

#[test]
fn receipt_replay_preserves_a_run_and_cannot_reverse_a_return_transfer() {
    let (desktop, cloud) = paired();
    let initial = desktop.open().status();
    let outbound = desktop.open().depart(initial, [1; 32]).unwrap();
    cloud.open().accept(&outbound, [1; 32]).unwrap();
    let run = cloud.run();
    cloud.open().accept(&outbound, [1; 32]).unwrap();
    assert_eq!(cloud.open().status(), run);
    assert!(cloud.acquire().is_err());

    cloud.open().confirm_reconciled(run).unwrap();
    let clean = cloud.open().status();
    let inbound = cloud.open().depart(clean, [2; 32]).unwrap();
    assert!(cloud.open().accept(&outbound, [1; 32]).is_err());
    assert!(cloud.acquire().is_err());
    assert!(desktop.acquire().is_err());
    desktop.open().accept(&inbound, [2; 32]).unwrap();
    assert!(desktop.open().depart(initial, [1; 32]).is_err());
    assert_eq!(desktop.run().generation, 2);
    assert!(cloud.acquire().is_err());
}

#[test]
fn wrong_mode_foreign_proof_and_bad_checkpoint_do_not_grant_ownership() {
    let (desktop, cloud) = paired();
    let (_other_desktop, other_cloud) = paired();
    assert!(matches!(
        acquire(cloud.root.path(), HubMode::Local),
        Err(Error::Refused(_))
    ));
    let waiting = cloud.open().status();
    assert!(cloud.open().depart(waiting, [1; 32]).is_err());
    let initial = desktop.open().status();
    let receipt = desktop.open().depart(initial, [1; 32]).unwrap();
    assert!(other_cloud.open().accept(&receipt, [1; 32]).is_err());
    assert!(other_cloud.acquire().is_err());
    assert!(cloud.open().accept(&receipt, [2; 32]).is_err());
    assert_eq!(cloud.open().status(), waiting);
    assert!(cloud.acquire().is_err());
    cloud.open().accept(&receipt, [1; 32]).unwrap();
}

#[test]
fn missing_or_corrupt_state_never_falls_back_to_unpaired_dispatch() {
    let (desktop, _) = paired();
    let state = desktop.root.path().join(DIRECTORY).join("state");
    fs::write(&state, b"{").unwrap();
    assert!(matches!(desktop.acquire(), Err(Error::Refused(_))));
    assert_eq!(fs::read(&state).unwrap(), b"{");
    fs::write(&state, [0; 4097]).unwrap();
    assert!(matches!(desktop.acquire(), Err(Error::Refused(_))));
    fs::remove_file(&state).unwrap();
    assert!(matches!(desktop.acquire(), Err(Error::Storage(_))));
    assert!(!state.exists());
}

#[test]
fn failed_fence_persistence_returns_no_receipt() {
    let (desktop, cloud) = paired();
    let owner = desktop.open();
    let initial = owner.status();
    // Force rename to fail even when the test runs with elevated permissions.
    let state = desktop.root.path().join(DIRECTORY).join("state");
    fs::remove_file(&state).unwrap();
    fs::create_dir(&state).unwrap();
    assert!(matches!(
        owner.depart(initial, [1; 32]),
        Err(Error::Storage(_))
    ));
    assert!(cloud.acquire().is_err());
}
