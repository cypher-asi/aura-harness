//! How many builds Aura runs at once on this computer.
//!
//! Agents' `cargo` commands, the local merge queue's checks and the app's
//! own rebuild of its cloud binary each start a full build, and every
//! build already asks for half the CPUs. Four of them at once froze an
//! 8-core computer. So a build first takes one of a few slots shared by
//! every Aura process of the user, and waits while all are taken.
//!
//! [`DEFAULT_LIMIT`] builds run at once. `AURA_BUILD_SLOTS` sets another
//! limit, and `0` turns the cap off. The app turns the cap on once
//! ([`enable`]); until it does, nothing waits ([`enabled`] is `None`), so
//! tests, the CLI and cloud machines build as they always did.
//!
//! ## Invariants
//!
//! - A slot is an exclusive lock on the file `slot-<n>.lock` in one
//!   folder (`~/.aura/build-slots`, or `AURA_BUILD_SLOTS_DIR`). The lock
//!   is the operating system's (`flock` on Unix), so it works between
//!   processes, a script takes the same slots with `flock(1)`
//!   (`scripts/build-slot.sh`), and a holder that dies frees its slot.
//! - A [`BuildSlot`] holds its slot until it is dropped.
//! - Nothing waits forever: after the longest wait it was given
//!   ([`MAX_WAIT`] for the callers here) a build runs without a slot,
//!   with a warning, so a stuck holder can't hang an agent or the queue.
//!   A folder that can't be written runs the build at once the same way.
//! - What runs under a slot gets [`HELD_ENV`] in its environment, and a
//!   process that has it takes no slot of its own ([`enabled`]): a check
//!   that runs these crates' tests can't wait for the slot it runs under.
//! - Slots are not handed out in order: a waiter asks again every
//!   [`POLL`], and whoever asks first after a slot is freed gets it.

use std::fs::{File, OpenOptions, TryLockError};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Builds that run at once unless [`LIMIT_ENV`] says otherwise: with
/// each build at half the CPUs, two fill the computer and no more.
pub const DEFAULT_LIMIT: usize = 2;
/// The most slots [`LIMIT_ENV`] can ask for.
const MAX_LIMIT: usize = 64;
/// The variable setting how many builds run at once; `0` is no cap.
pub const LIMIT_ENV: &str = "AURA_BUILD_SLOTS";
/// The variable naming the folder of the slots' lock files.
pub const DIR_ENV: &str = "AURA_BUILD_SLOTS_DIR";
/// Set to `1` on what runs under a slot, or after the wait for one.
pub const HELD_ENV: &str = "AURA_BUILD_SLOT";
/// How long Aura's builds wait for a slot before they run without one.
pub const MAX_WAIT: Duration = Duration::from_secs(10 * 60);
/// How often a waiter asks again.
pub const POLL: Duration = Duration::from_millis(500);

static ENABLED: OnceLock<BuildSlots> = OnceLock::new();

/// Turn the cap on for this process, with `slots`. The first call wins.
pub fn enable(slots: BuildSlots) {
    // A second call loses on purpose: one process, one cap.
    let _ = ENABLED.set(slots);
}

/// [`enable`] the cap the environment asks for ([`BuildSlots::from_env`]);
/// nothing when it asks for none.
pub fn enable_from_env() {
    if let Some(slots) = BuildSlots::from_env() {
        tracing::info!(
            limit = slots.limit,
            dir = %slots.dir.display(),
            "Builds started here run at most {} at a time ({LIMIT_ENV})",
            slots.limit
        );
        enable(slots);
    }
}

/// The slots this process's builds take: `None` before [`enable`], and
/// in a process that already runs under a slot ([`HELD_ENV`]).
#[must_use]
pub fn enabled() -> Option<&'static BuildSlots> {
    if std::env::var_os(HELD_ENV).is_some() {
        return None;
    }
    ENABLED.get()
}

/// A folder of slots and how many it has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildSlots {
    dir: PathBuf,
    limit: usize,
}

impl BuildSlots {
    /// `limit` slots (at least one) in `dir`.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>, limit: usize) -> Self {
        Self {
            dir: dir.into(),
            limit: limit.max(1),
        }
    }

    /// The slots the environment asks for: [`LIMIT_ENV`] of them (else
    /// [`DEFAULT_LIMIT`]) in [`DIR_ENV`] (else `~/.aura/build-slots`,
    /// whatever `AURA_HOME` is, so every Aura of the user shares them).
    /// `None` when the limit is `0`.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        let limit = limit_from(std::env::var(LIMIT_ENV).ok().as_deref());
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
        let dir = dir_from(
            std::env::var_os(DIR_ENV).map(PathBuf::from),
            home.map(PathBuf::from),
        );
        (limit > 0).then(|| Self::new(dir, limit))
    }

    /// How many builds run at once.
    #[must_use]
    pub const fn limit(&self) -> usize {
        self.limit
    }

    /// A free slot, when there is one.
    ///
    /// # Errors
    ///
    /// When the folder or a lock file can't be made or locked.
    pub fn try_acquire(&self) -> std::io::Result<Option<BuildSlot>> {
        std::fs::create_dir_all(&self.dir)?;
        for index in 1..=self.limit {
            let file = OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(slot_path(&self.dir, index))?;
            match file.try_lock() {
                Ok(()) => return Ok(Some(BuildSlot::held(file))),
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(error)) => return Err(error),
            }
        }
        Ok(None)
    }

    /// A slot, waiting up to `max_wait` for one with `sleep` between
    /// tries (`tokio::time::sleep`). After `max_wait`, or when the
    /// folder can't be used, the [`BuildSlot`] holds none and the build
    /// runs anyway. Dropping the future stops the wait.
    pub async fn acquire<F: Future<Output = ()>>(
        &self,
        max_wait: Duration,
        sleep: impl Fn(Duration) -> F,
    ) -> BuildSlot {
        let started = Instant::now();
        loop {
            if let Some(slot) = self.poll(started, max_wait) {
                return slot;
            }
            sleep(POLL).await;
        }
    }

    /// [`Self::acquire`] on a thread that may block.
    #[must_use]
    pub fn acquire_blocking(&self, max_wait: Duration) -> BuildSlot {
        let started = Instant::now();
        loop {
            if let Some(slot) = self.poll(started, max_wait) {
                return slot;
            }
            std::thread::sleep(POLL.min(max_wait));
        }
    }

    /// One try of a wait that began at `started`: the slot, or the
    /// [`BuildSlot`] without one that ends the wait; `None` to try again.
    fn poll(&self, started: Instant, max_wait: Duration) -> Option<BuildSlot> {
        let waited = started.elapsed();
        match self.try_acquire() {
            Ok(Some(slot)) => {
                if waited >= POLL {
                    tracing::info!(waited_secs = waited.as_secs(), "Got a build slot");
                }
                Some(slot.after(waited))
            }
            Ok(None) if waited < max_wait => None,
            Ok(None) => {
                tracing::warn!(
                    limit = self.limit,
                    waited_secs = waited.as_secs(),
                    "No build slot came free; building without one"
                );
                Some(BuildSlot::none(waited))
            }
            Err(error) => {
                tracing::warn!(
                    dir = %self.dir.display(),
                    %error,
                    "Build slots can't be used; building without one"
                );
                Some(BuildSlot::none(waited))
            }
        }
    }
}

/// A build's slot, held until this is dropped. One a build got after
/// too long a wait holds none ([`Self::is_held`]).
#[derive(Debug)]
pub struct BuildSlot {
    /// The locked file; closing it frees the slot
    file: Option<File>,
    waited: Duration,
}

impl BuildSlot {
    fn held(file: File) -> Self {
        Self {
            file: Some(file),
            waited: Duration::ZERO,
        }
    }

    const fn none(waited: Duration) -> Self {
        Self { file: None, waited }
    }

    const fn after(mut self, waited: Duration) -> Self {
        self.waited = waited;
        self
    }

    /// Whether a slot is held, rather than given up on.
    #[must_use]
    pub const fn is_held(&self) -> bool {
        self.file.is_some()
    }

    /// How long the build waited for it.
    #[must_use]
    pub const fn waited(&self) -> Duration {
        self.waited
    }
}

/// The lock file of slot `index` (from 1) in `dir`.
fn slot_path(dir: &Path, index: usize) -> PathBuf {
    dir.join(format!("slot-{index}.lock"))
}

/// The limit `value` of [`LIMIT_ENV`] asks for: [`DEFAULT_LIMIT`] when
/// unset or not a number, at most [`MAX_LIMIT`], and `0` for no cap.
fn limit_from(value: Option<&str>) -> usize {
    value
        .and_then(|value| value.trim().parse::<usize>().ok())
        .map_or(DEFAULT_LIMIT, |limit| limit.min(MAX_LIMIT))
}

/// The slots' folder: `named` ([`DIR_ENV`]), else under the user's
/// `home`, else under the temp folder.
fn dir_from(named: Option<PathBuf>, home: Option<PathBuf>) -> PathBuf {
    named
        .filter(|dir| !dir.as_os_str().is_empty())
        .or_else(|| home.map(|home| home.join(".aura").join("build-slots")))
        .unwrap_or_else(|| std::env::temp_dir().join("aura-build-slots"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots(limit: usize) -> (tempfile::TempDir, BuildSlots) {
        let dir = tempfile::tempdir().expect("a temp folder");
        let slots = BuildSlots::new(dir.path().join("slots"), limit);
        (dir, slots)
    }

    #[test]
    fn only_the_limit_is_held_at_once_and_a_dropped_slot_is_free_again() {
        let (_dir, slots) = slots(2);
        let first = slots.try_acquire().expect("usable").expect("one free");
        let second = slots.try_acquire().expect("usable").expect("two free");
        assert!(first.is_held() && second.is_held());
        assert!(slots.try_acquire().expect("usable").is_none(), "both taken");
        drop(first);
        assert!(slots.try_acquire().expect("usable").is_some(), "freed");
    }

    #[test]
    fn two_handles_on_one_folder_share_its_slots() {
        let (dir, slots) = slots(1);
        let other = BuildSlots::new(dir.path().join("slots"), 1);
        let held = slots.try_acquire().expect("usable").expect("free");
        assert!(other.try_acquire().expect("usable").is_none());
        drop(held);
        assert!(other.try_acquire().expect("usable").is_some());
    }

    #[test]
    fn a_wait_past_its_limit_builds_without_a_slot() {
        let (_dir, slots) = slots(1);
        let _held = slots.try_acquire().expect("usable").expect("free");
        let late = slots.acquire_blocking(Duration::from_millis(20));
        assert!(!late.is_held());
        assert!(late.waited() >= Duration::from_millis(20));
    }

    #[test]
    fn a_waiter_gets_the_slot_once_it_is_freed() {
        let (_dir, slots) = slots(1);
        let held = slots.try_acquire().expect("usable").expect("free");
        let got = std::thread::scope(|scope| {
            let waiter = scope.spawn(|| slots.acquire_blocking(Duration::from_secs(60)));
            drop(held);
            waiter.join().expect("the waiter ran")
        });
        assert!(got.is_held());
    }

    #[tokio::test]
    async fn an_async_wait_gets_a_free_slot_at_once() {
        let (_dir, slots) = slots(1);
        let slot = slots
            .acquire(Duration::from_secs(60), tokio::time::sleep)
            .await;
        assert!(slot.is_held());
        assert!(slot.waited() < POLL);
    }

    #[test]
    fn a_folder_that_cannot_be_made_builds_without_a_slot() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let file = dir.path().join("file");
        std::fs::write(&file, b"").expect("written");
        let slots = BuildSlots::new(file.join("slots"), 2);
        assert!(slots.try_acquire().is_err());
        assert!(!slots.acquire_blocking(Duration::from_secs(60)).is_held());
    }

    #[test]
    fn the_limit_is_read_and_kept_in_range() {
        assert_eq!(limit_from(None), DEFAULT_LIMIT);
        assert_eq!(limit_from(Some(" 1 ")), 1);
        assert_eq!(limit_from(Some("0")), 0, "no cap");
        assert_eq!(limit_from(Some("1000")), MAX_LIMIT);
        assert_eq!(limit_from(Some("-1")), DEFAULT_LIMIT);
        assert_eq!(limit_from(Some("two")), DEFAULT_LIMIT);
        assert_eq!(BuildSlots::new("x", 0).limit(), 1, "a cap has a slot");
    }

    #[test]
    fn the_folder_is_the_named_one_else_under_the_users_home() {
        let home = Some(PathBuf::from("/home/u"));
        assert_eq!(
            dir_from(Some(PathBuf::from("/slots")), home.clone()),
            PathBuf::from("/slots")
        );
        assert_eq!(
            dir_from(Some(PathBuf::new()), home.clone()),
            PathBuf::from("/home/u/.aura/build-slots")
        );
        assert_eq!(
            dir_from(None, home),
            PathBuf::from("/home/u/.aura/build-slots")
        );
        assert!(dir_from(None, None).ends_with("aura-build-slots"));
    }
}
