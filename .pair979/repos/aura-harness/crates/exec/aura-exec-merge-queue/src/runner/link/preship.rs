//! Pre-ship checks on the runner, asked through the hub's link
//! ([`super::super::preship`]): start a job, then read it until it ends.
//! A runner the link can't use answers [`PreshipAsk::Unavailable`], and
//! the ship checks on its own machine instead.

use super::RunnerLink;
use crate::runner::{PreshipJob, PreshipRequest, PreshipState, RunnerApi, PRESHIP_LIMIT};
use std::sync::atomic::Ordering;
use std::time::Duration;

/// How often the hub reads a pre-ship job.
pub const PRESHIP_POLL: Duration = Duration::from_secs(5);
/// Reads in a row that may fail before the runner is given up on.
const READ_MISSES: u32 = 3;
/// How long past the runner's own limit the hub waits for a verdict.
const GRACE: Duration = Duration::from_secs(120);

/// What asking the runner for a pre-ship check came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreshipAsk {
    /// The runner checked it, or said why it couldn't
    Done(PreshipState),
    /// The runner can't be asked; the ship checks on its own machine
    Unavailable(String),
}

impl RunnerLink {
    /// Have the runner check `request`'s commit and wait for its verdict:
    /// for the request's own limit and a read more, else the runner's.
    pub async fn preship(&self, request: &PreshipRequest) -> PreshipAsk {
        let wait = request.limit_secs.map_or(PRESHIP_LIMIT + GRACE, |secs| {
            Duration::from_secs(secs) + PRESHIP_POLL * 2
        });
        self.preship_every(request, PRESHIP_POLL, wait).await
    }

    /// [`Self::preship`], reading the job every `every`, for at most
    /// `limit`.
    pub async fn preship_every(
        &self,
        request: &PreshipRequest,
        every: Duration,
        limit: Duration,
    ) -> PreshipAsk {
        if let Some(why) = self.unusable() {
            return PreshipAsk::Unavailable(why);
        }
        let api = self.api.as_ref();
        let deadline = tokio::time::Instant::now() + limit;
        let mut job = match start(api, request).await {
            Ok(job) => job,
            Err(unavailable) => return unavailable,
        };
        let (mut resent, mut misses) = (false, 0_u32);
        loop {
            if job.state.is_done() {
                return PreshipAsk::Done(job.state);
            }
            if tokio::time::Instant::now() + every > deadline {
                return PreshipAsk::Done(PreshipState::Unfinished {
                    reason: format!("the runner gave no verdict in {}s", limit.as_secs()),
                });
            }
            tokio::time::sleep(every).await;
            match RunnerApi::preship_status(api, &job.id).await {
                Ok(Some(read)) => {
                    misses = 0;
                    job = read;
                }
                Ok(None) if !resent => {
                    tracing::info!(id = %job.id, "The runner lost its pre-ship job; asking again");
                    resent = true;
                    job = match start(api, request).await {
                        Ok(job) => job,
                        Err(unavailable) => return unavailable,
                    };
                }
                Ok(None) => {
                    return PreshipAsk::Unavailable(
                        "the runner lost the pre-ship job twice".to_string(),
                    );
                }
                Err(error) => {
                    misses += 1;
                    if misses >= READ_MISSES {
                        return PreshipAsk::Unavailable(format!(
                            "the runner can't be reached ({error})"
                        ));
                    }
                }
            }
        }
    }

    /// Why the link can't be asked for a check now: stopped, or its last
    /// poll missed.
    fn unusable(&self) -> Option<String> {
        if self.is_stopped() {
            return Some("the runner was stopped".to_string());
        }
        if self.misses.load(Ordering::SeqCst) > 0 {
            let why = self
                .last_error()
                .unwrap_or_else(|| "it missed a poll".to_string());
            return Some(format!("the runner can't be reached ({why})"));
        }
        None
    }
}

/// Have `api` start `request`'s job; what to answer when it won't.
async fn start(api: &dyn RunnerApi, request: &PreshipRequest) -> Result<PreshipJob, PreshipAsk> {
    api.preship_start(request)
        .await
        .map_err(|error| PreshipAsk::Unavailable(format!("the runner refused it ({error})")))
}
