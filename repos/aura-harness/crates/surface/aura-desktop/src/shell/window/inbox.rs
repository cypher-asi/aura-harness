//! The session's commands on their way to the shell. A thread of the
//! window's own takes them into an inbox and wakes the loop, which
//! applies them a few milliseconds' worth at a time between input and
//! frames.

use super::Wake;
use crate::shell::Shell;
use aura_ui::events::UiCommand;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Notify};

/// Most commands taken from the session at once.
pub(super) const MAX_BATCH: usize = 1024;
/// Commands the inbox holds before the session is made to wait for the
/// window to take them.
pub(super) const INBOX_ROOM: usize = 4 * MAX_BATCH;
/// Longest the loop applies commands for at once. However many are
/// waiting, input and frames wait at most about this long for them.
const COMMAND_BUDGET: Duration = Duration::from_millis(4);

/// Commands from the session that the window has not taken yet.
#[derive(Default)]
pub(super) struct Inbox {
    queue: Mutex<Vec<UiCommand>>,
    /// Whether the loop was woken for the queue and has not taken it
    waking: AtomicBool,
    /// Told when the queue is taken, or the inbox closed
    room: Notify,
    /// The window is gone: nothing takes the queue any more
    closed: AtomicBool,
}

impl Inbox {
    /// Everything waiting.
    pub(super) fn take(&self) -> Vec<UiCommand> {
        // Before the queue is emptied: a command put in after that wakes
        // the loop again.
        self.waking.store(false, Ordering::Release);
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        let batch = std::mem::take(&mut *queue);
        drop(queue);
        self.room.notify_one();
        batch
    }

    /// The window closed. The pump stops, dropping its end of the
    /// session's channel, so the session's sends fail at once instead of
    /// waiting on a window that will never take them, which would hold
    /// its shutdown up until its graces ran out.
    pub(super) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.room.notify_one();
    }
}

/// Move the session's commands into `inbox` as they come, waking the
/// loop with `wake` when it isn't already awake for them. Ends when the
/// session does, when `wake` says the loop is gone, or when the inbox is
/// closed ([`Inbox::close`]).
pub(super) async fn pump(
    mut commands: mpsc::Receiver<UiCommand>,
    inbox: Arc<Inbox>,
    wake: impl Fn(Wake) -> bool,
) {
    let mut batch = Vec::new();
    loop {
        if commands.recv_many(&mut batch, MAX_BATCH).await == 0 {
            wake(Wake::SessionEnded);
            return;
        }
        loop {
            if inbox.closed.load(Ordering::Acquire) {
                return;
            }
            {
                let mut queue = inbox.queue.lock().unwrap_or_else(PoisonError::into_inner);
                if queue.len() < INBOX_ROOM {
                    queue.append(&mut batch);
                    break;
                }
            }
            // The window is behind. Leave the rest in the channel, which
            // holds the session up when it fills, until this is taken.
            inbox.room.notified().await;
        }
        if !inbox.waking.swap(true, Ordering::AcqRel) && !wake(Wake::Commands) {
            return;
        }
    }
}

/// The inbox, and the commands taken from it that time ran out for.
pub(super) struct Intake {
    inbox: Arc<Inbox>,
    left: VecDeque<UiCommand>,
    pub(super) applied: usize,
}

impl Intake {
    pub(super) fn new(inbox: Arc<Inbox>) -> Self {
        Self {
            inbox,
            left: VecDeque::new(),
            applied: 0,
        }
    }

    /// Apply commands to `shell` for up to [`COMMAND_BUDGET`].
    pub(super) fn apply(&mut self, shell: &mut Shell) {
        self.apply_for(shell, COMMAND_BUDGET);
    }

    pub(super) fn pending(&self) -> usize {
        self.left.len()
    }

    /// Whether commands were left for want of time, for the loop to go on
    /// with as soon as it has looked for input.
    pub(super) fn behind(&self) -> bool {
        !self.left.is_empty()
    }

    /// Apply commands to `shell`, in order, until `budget` has passed: the
    /// ones left over first, then the inbox's. One is applied however
    /// short `budget` is. The inbox is only taken once none are left
    /// over, so a window that is behind holds the session up instead of
    /// keeping ever more.
    pub(super) fn apply_for(&mut self, shell: &mut Shell, budget: Duration) {
        if self.left.is_empty() {
            if !self.inbox.waking.load(Ordering::Acquire) {
                return;
            }
            self.left = self.inbox.take().into();
            if self.left.is_empty() {
                return;
            }
        }
        let started = Instant::now();
        let mut first = true;
        let left = &mut self.left;
        let before = left.len();
        shell.commands(std::iter::from_fn(|| {
            if !std::mem::take(&mut first) && started.elapsed() >= budget {
                return None;
            }
            left.pop_front()
        }));
        self.applied = before - left.len();
    }
}
