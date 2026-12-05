//! One keyring call's answer, waited on by every caller that shares it.

use super::{lock, KeyringError};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use tokio::runtime::{Handle, RuntimeFlavor};

/// The answer to one call, once the keyring thread has it.
pub(super) struct Reply<T> {
    answer: Mutex<Answer<T>>,
    ready: Condvar,
}

struct Answer<T> {
    value: Option<Result<T, KeyringError>>,
    /// Callers waiting now
    waiting: usize,
}

impl<T> Default for Reply<T> {
    fn default() -> Self {
        Self {
            answer: Mutex::new(Answer {
                value: None,
                waiting: 0,
            }),
            ready: Condvar::new(),
        }
    }
}

impl<T: Clone> Reply<T> {
    /// Give every waiter `value`.
    pub(super) fn complete(&self, value: Result<T, KeyringError>) {
        lock(&self.answer).value = Some(value);
        self.ready.notify_all();
    }

    /// The answer, or [`KeyringError::TimedOut`] once `deadline` passes.
    ///
    /// On a multi-thread tokio runtime the wait gives up its worker
    /// thread first, so the runtime's other tasks keep running.
    pub(super) fn wait(&self, deadline: Instant, limit: Duration) -> Result<T, KeyringError> {
        let wait = || self.wait_blocking(deadline, limit);
        match Handle::try_current() {
            Ok(handle) if handle.runtime_flavor() == RuntimeFlavor::MultiThread => {
                tokio::task::block_in_place(wait)
            }
            // A current-thread runtime can't hand its thread over; the
            // wait is bounded by `limit` all the same.
            _ => wait(),
        }
    }

    fn wait_blocking(&self, deadline: Instant, limit: Duration) -> Result<T, KeyringError> {
        let mut answer = lock(&self.answer);
        answer.waiting += 1;
        let value = loop {
            if let Some(value) = &answer.value {
                break value.clone();
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break Err(KeyringError::TimedOut { after: limit });
            }
            answer = self
                .ready
                .wait_timeout(answer, left)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        };
        answer.waiting -= 1;
        value
    }

    /// How many callers wait now.
    #[cfg(test)]
    pub(super) fn waiting(&self) -> usize {
        lock(&self.answer).waiting
    }
}
