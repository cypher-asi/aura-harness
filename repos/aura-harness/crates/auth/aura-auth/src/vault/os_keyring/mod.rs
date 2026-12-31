//! Every call into the OS keyring, on one thread of its own and with a
//! time limit.
//!
//! The keyring can stall: after gnome-keyring-daemon restarts, its login
//! keyring is locked, and an unlock prompt may wait for a person who is
//! not there. A caller must never wait on that, least of all a tokio
//! worker thread, whose stall freezes the whole app.
//!
//! # Invariants
//!
//! - Keyring calls run only on the `aura-keyring` thread, one at a time,
//!   against a backend made on that thread.
//! - A caller waits at most its limit ([`KEYRING_TIMEOUT`]) and then gets
//!   [`KeyringError::TimedOut`]. On a multi-thread tokio runtime the wait
//!   gives up its worker ([`tokio::task::block_in_place`]), so the
//!   runtime's other tasks keep running.
//! - A job whose caller has given up by the time the thread reaches it is
//!   not run: a save the caller already wrote elsewhere never lands late.
//! - While a call has been running for longer than the limit, new calls
//!   fail at once with [`KeyringError::Busy`] instead of queueing behind it.
//! - Reads of one entry that overlap share one call.
//! - No read, save or delete opens an unlock prompt: a locked keyring is
//!   [`KeyringError::Locked`], unavailable for now.
//! - [`Keyring::unlock`] is the one call that may show the OS unlock
//!   prompt, and only a person's explicit "Unlock keyring" action makes
//!   it. It runs on the same thread with the same deadline rules, but a
//!   limit of [`UNLOCK_TIMEOUT`]: typing a password takes longer than
//!   [`KEYRING_TIMEOUT`]. While the prompt is up, other calls get
//!   [`KeyringError::Busy`] once it has run past their limit.

pub(crate) mod fake;
mod reply;
#[cfg(test)]
mod tests;
#[cfg(any(windows, test))]
mod windows_plans;
mod worker;

// The platform's backend, as `platform::backend`.
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd"))]
#[path = "secret_service.rs"]
mod platform;
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[path = "native.rs"]
mod platform;
#[cfg(not(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "macos",
    target_os = "windows"
)))]
#[path = "none.rs"]
mod platform;

use reply::Reply;
use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use worker::Job;
use zeroize::Zeroizing;

/// How long a caller waits for the keyring before giving up.
pub(crate) const KEYRING_TIMEOUT: Duration = Duration::from_secs(5);

/// How long an unlock waits for a person to answer the OS prompt.
pub(crate) const UNLOCK_TIMEOUT: Duration = Duration::from_secs(60);

/// Keyring service identifier used for every credential entry.
pub(crate) const KEYRING_SERVICE: &str = "aura";

/// One platform's keyring. Runs on the keyring thread only, so it need
/// not be `Send`.
pub(crate) trait Backend {
    /// Entry `aura/<user>`; `None` when there is none.
    fn read(&mut self, user: &str) -> Result<Option<String>, KeyringError>;
    /// Store `secret` as entry `aura/<user>`, replacing any.
    fn save(&mut self, user: &str, secret: &str) -> Result<(), KeyringError>;
    /// Delete entry `aura/<user>`; succeeds when there is none.
    fn delete(&mut self, user: &str) -> Result<(), KeyringError>;
    /// Unlock the keyring aura's entries are in, showing the OS prompt
    /// for at most `limit`. Succeeds when nothing is locked.
    fn unlock(&mut self, limit: Duration) -> Result<(), KeyringError>;
}

/// Why the keyring gave no answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum KeyringError {
    /// The entry or its collection is locked; unlocking it needs a
    /// prompt, which only [`Keyring::unlock`] opens. Unavailable for now.
    #[error(
        "the OS keyring is locked; unlock it with Unlock keyring (/unlock-keyring) \
         or by signing in to the desktop again"
    )]
    Locked,
    /// No Secret Service, or no D-Bus, right now.
    #[error("the OS keyring is unavailable: {0}")]
    Unavailable(String),
    /// This call passed its limit.
    #[error("the OS keyring did not answer within {after:?}")]
    TimedOut {
        /// The limit
        after: Duration,
    },
    /// An earlier call has been stuck for longer than the limit.
    #[error("the OS keyring has not answered an earlier call for {secs}s")]
    Busy {
        /// How long the earlier call has run, in seconds
        secs: u64,
    },
    /// The machine has no keychain backend (macOS, Windows, others).
    // The Secret Service backend never answers it: a missing D-Bus or
    // daemon may only be for now, so it is `Unavailable` there.
    #[cfg_attr(
        any(target_os = "linux", target_os = "freebsd", target_os = "openbsd"),
        allow(dead_code)
    )]
    #[error("no OS keyring on this machine: {0}")]
    NoStorage(String),
    /// Anything else.
    #[error("OS keyring error: {0}")]
    Failed(String),
}

impl KeyringError {
    /// Whether the keyring could not be reached for now, so a secret may
    /// go to the fallback file instead.
    pub(crate) fn is_unavailable(&self) -> bool {
        !matches!(self, Self::Failed(_))
    }
}

/// What the caller and the keyring thread share.
#[derive(Default)]
struct Shared {
    /// Reads in flight, by entry
    reads: Mutex<HashMap<String, Arc<Reply<Option<String>>>>>,
    /// When the call the thread is running started
    running_since: Mutex<Option<Instant>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A handle on the keyring thread. Cheap to clone; every clone talks to
/// the same thread.
#[derive(Clone)]
pub(crate) struct Keyring {
    jobs: std::sync::mpsc::Sender<Job>,
    shared: Arc<Shared>,
    timeout: Duration,
}

impl fmt::Debug for Keyring {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Keyring")
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl Keyring {
    /// The OS keyring of this process, its thread started on first use.
    pub(crate) fn system() -> Self {
        static SYSTEM: OnceLock<Keyring> = OnceLock::new();
        SYSTEM
            .get_or_init(|| Self::spawn(platform::backend, KEYRING_TIMEOUT))
            .clone()
    }

    /// A keyring thread running the backend `make` builds there, whose
    /// callers wait at most `timeout`.
    pub(crate) fn spawn(
        make: impl FnOnce() -> Box<dyn Backend> + Send + 'static,
        timeout: Duration,
    ) -> Self {
        let shared = Arc::new(Shared::default());
        let jobs = worker::start(Arc::clone(&shared), Box::new(make), timeout);
        Self {
            jobs,
            shared,
            timeout,
        }
    }

    /// Entry `aura/<user>`; `None` when there is none. Overlapping reads
    /// of one entry share one call.
    ///
    /// # Errors
    /// The keyring is locked, unreachable, stuck or slower than the limit.
    pub(crate) fn read(&self, user: &str) -> Result<Option<String>, KeyringError> {
        let deadline = Instant::now() + self.timeout;
        let reply = {
            let mut reads = lock(&self.shared.reads);
            self.check_not_stuck()?;
            if let Some(reply) = reads.get(user) {
                Arc::clone(reply)
            } else {
                let reply = Arc::new(Reply::default());
                self.submit(Job::Read {
                    user: user.to_owned(),
                    deadline,
                    reply: Arc::clone(&reply),
                })?;
                reads.insert(user.to_owned(), Arc::clone(&reply));
                reply
            }
        };
        reply.wait(deadline, self.timeout)
    }

    /// Store `secret` as entry `aura/<user>`.
    ///
    /// # Errors
    /// As [`Self::read`]; a save that timed out is never run later.
    pub(crate) fn save(&self, user: &str, secret: &str) -> Result<(), KeyringError> {
        self.check_not_stuck()?;
        let deadline = Instant::now() + self.timeout;
        let reply = Arc::new(Reply::default());
        self.submit(Job::Save {
            user: user.to_owned(),
            secret: Zeroizing::new(secret.to_owned()),
            deadline,
            reply: Arc::clone(&reply),
        })?;
        reply.wait(deadline, self.timeout)
    }

    /// Delete entry `aura/<user>`; succeeds when there is none.
    ///
    /// # Errors
    /// As [`Self::save`].
    pub(crate) fn delete(&self, user: &str) -> Result<(), KeyringError> {
        self.check_not_stuck()?;
        let deadline = Instant::now() + self.timeout;
        let reply = Arc::new(Reply::default());
        self.submit(Job::Delete {
            user: user.to_owned(),
            deadline,
            reply: Arc::clone(&reply),
        })?;
        reply.wait(deadline, self.timeout)
    }

    /// Unlock the keyring, showing the OS unlock prompt for at most
    /// [`UNLOCK_TIMEOUT`]. The only call that may prompt; for a person's
    /// explicit unlock action, never for a background read.
    ///
    /// # Errors
    /// [`KeyringError::Locked`] when the prompt was dismissed or not
    /// answered in time; else as [`Self::save`].
    pub(crate) fn unlock(&self) -> Result<(), KeyringError> {
        self.unlock_within(UNLOCK_TIMEOUT)
    }

    /// [`Self::unlock`] with a prompt limit of `limit`.
    pub(crate) fn unlock_within(&self, limit: Duration) -> Result<(), KeyringError> {
        self.check_not_stuck()?;
        let deadline = Instant::now() + limit;
        let reply = Arc::new(Reply::default());
        self.submit(Job::Unlock {
            limit,
            deadline,
            reply: Arc::clone(&reply),
        })?;
        reply.wait(deadline, limit)
    }

    /// [`KeyringError::Busy`] while a call has run past the limit.
    fn check_not_stuck(&self) -> Result<(), KeyringError> {
        match *lock(&self.shared.running_since) {
            Some(since) if since.elapsed() >= self.timeout => Err(KeyringError::Busy {
                secs: since.elapsed().as_secs(),
            }),
            _ => Ok(()),
        }
    }

    fn submit(&self, job: Job) -> Result<(), KeyringError> {
        self.jobs
            .send(job)
            .map_err(|_| KeyringError::Failed("the keyring thread is not running".into()))
    }

    /// How many callers wait on the read of `user` now; for tests to
    /// know every reader has joined.
    #[cfg(test)]
    pub(crate) fn readers_waiting(&self, user: &str) -> usize {
        lock(&self.shared.reads)
            .get(user)
            .map_or(0, |reply| reply.waiting())
    }
}
