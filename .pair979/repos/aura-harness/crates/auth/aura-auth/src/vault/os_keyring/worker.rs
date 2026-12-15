//! The `aura-keyring` thread: runs keyring jobs one at a time.

use super::reply::Reply;
use super::{lock, Backend, KeyringError, Shared};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{debug, warn};
use zeroize::Zeroizing;

/// Builds the backend, on the keyring thread.
pub(super) type MakeBackend = Box<dyn FnOnce() -> Box<dyn Backend> + Send>;

/// One call for the keyring thread, with the time its caller stops
/// waiting.
pub(super) enum Job {
    Read {
        user: String,
        deadline: Instant,
        reply: Arc<Reply<Option<String>>>,
    },
    Save {
        user: String,
        secret: Zeroizing<String>,
        deadline: Instant,
        reply: Arc<Reply<()>>,
    },
    Delete {
        user: String,
        deadline: Instant,
        reply: Arc<Reply<()>>,
    },
    /// Show the unlock prompt for at most `limit`
    Unlock {
        limit: Duration,
        deadline: Instant,
        reply: Arc<Reply<()>>,
    },
}

impl Job {
    fn deadline(&self) -> Instant {
        match self {
            Self::Read { deadline, .. }
            | Self::Save { deadline, .. }
            | Self::Delete { deadline, .. }
            | Self::Unlock { deadline, .. } => *deadline,
        }
    }

    /// How long its caller waits: `default`, or an unlock's own limit.
    fn limit(&self, default: Duration) -> Duration {
        match self {
            Self::Unlock { limit, .. } => *limit,
            _ => default,
        }
    }
}

/// Start the keyring thread; jobs go to the returned sender. When the
/// thread can't be started the sender's receiver is gone, so every call
/// fails at once instead of waiting.
pub(super) fn start(shared: Arc<Shared>, make: MakeBackend, limit: Duration) -> Sender<Job> {
    let (jobs, queue) = mpsc::channel();
    let started = std::thread::Builder::new()
        .name("aura-keyring".into())
        .spawn(move || run(&queue, &shared, make, limit));
    if let Err(e) = started {
        warn!(error = %e, "Could not start the keyring thread; the OS keyring is unavailable");
    }
    jobs
}

fn run(queue: &Receiver<Job>, shared: &Shared, make: MakeBackend, limit: Duration) {
    let mut backend = make();
    for job in queue {
        let now = Instant::now();
        if job.deadline() <= now {
            // Its caller has stopped waiting and moved on (a save went to
            // the fallback file): running it now could undo that.
            debug!("Skipping a keyring call its caller gave up on");
            let after = job.limit(limit);
            finish(shared, job, Err(KeyringError::TimedOut { after }));
            continue;
        }
        *lock(&shared.running_since) = Some(now);
        let answer = perform(backend.as_mut(), &job);
        *lock(&shared.running_since) = None;
        finish(shared, job, answer);
    }
}

/// What a job's call answered; `Ok(None)` for saves and deletes.
type Answer = Result<Option<String>, KeyringError>;

fn perform(backend: &mut dyn Backend, job: &Job) -> Answer {
    match job {
        Job::Read { user, .. } => backend.read(user),
        Job::Save { user, secret, .. } => backend.save(user, secret).map(|()| None),
        Job::Delete { user, .. } => backend.delete(user).map(|()| None),
        Job::Unlock { limit, .. } => backend.unlock(*limit).map(|()| None),
    }
}

fn finish(shared: &Shared, job: Job, answer: Answer) {
    match job {
        Job::Read { user, reply, .. } => {
            // Later reads ask the keyring again rather than join this one.
            let mut reads = lock(&shared.reads);
            if reads.get(&user).is_some_and(|r| Arc::ptr_eq(r, &reply)) {
                reads.remove(&user);
            }
            drop(reads);
            reply.complete(answer);
        }
        Job::Save { reply, .. } | Job::Delete { reply, .. } | Job::Unlock { reply, .. } => {
            reply.complete(answer.map(|_| ()));
        }
    }
}
