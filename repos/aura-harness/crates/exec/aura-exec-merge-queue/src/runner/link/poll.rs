//! Both controller and follower submit pushes, mirror and settle results.
//! Only the desktop controller can write a manual pause or hand back a lease.

use super::{LinkState, Poll, QueueError, RunnerLink, RunnerPage};
use crate::runner::RunnerError;
use std::sync::atomic::Ordering;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Controller,
    Follower,
}

impl RunnerLink {
    /// One poll: read the runner's queue with its newest `finished`
    /// finished entries, send it the changes by hand kept for it, mirror
    /// it into the hub's, send what it lacks, and say who lands. Hands
    /// the lease back when the hub holds it and the runner answers again.
    pub async fn sync(&self, finished: usize) -> LinkState {
        self.poll(finished).await.state
    }

    /// [`Self::sync`], also saying which entries came from the runner. The
    /// runner's finishes and holds are announced on the hub's queue
    /// ([`crate::MergeQueue::mirror`]), so its notices and broken-target reports
    /// go on as when the hub lands.
    pub async fn poll(&self, finished: usize) -> Poll {
        self.poll_as(finished, Role::Controller).await
    }

    /// Mirror and submit work without changing the incumbent's holds,
    /// replaying desktop actions or initiating a transfer.
    pub async fn poll_follower(&self, finished: usize) -> Poll {
        self.poll_as(finished, Role::Follower).await
    }

    async fn poll_as(&self, finished: usize, role: Role) -> Poll {
        tokio::select! {
            biased;
            () = self.stop.cancelled() => Poll { state: LinkState::Stopped, added: Vec::new() },
            poll = self.poll_running(finished, role) => poll,
        }
    }

    async fn poll_running(&self, finished: usize, role: Role) -> Poll {
        let page = match self.api.page(finished).await {
            Ok(page) => page,
            Err(error) => {
                let state = self.missed(&error);
                self.settle_landed(role).await;
                return Poll {
                    state,
                    added: Vec::new(),
                };
            }
        };
        if role == Role::Controller && self.lease.holds().await {
            self.clear_error();
            return Poll {
                state: self.hand_back(&page).await,
                added: Vec::new(),
            };
        }
        if !self.close_gate() {
            return Poll {
                state: LinkState::Stopped,
                added: Vec::new(),
            };
        }
        let page = match role {
            Role::Controller => self.after_unsent(page, finished).await,
            Role::Follower => page,
        };
        let added = match self.mirror_page(&page, role).await {
            Ok(added) => added,
            Err(error) => {
                let why = RunnerError(format!("Could not save the runner's queue: {error}"));
                return Poll {
                    state: self.missed(&why),
                    added: Vec::new(),
                };
            }
        };
        if role == Role::Controller {
            self.match_pause(&page).await;
        }
        let state = self.submission_state(&page).await;
        self.settle_landed(role).await;
        Poll { state, added }
    }

    async fn submission_state(&self, page: &RunnerPage) -> LinkState {
        match self.resend(page).await {
            Ok(()) => {
                self.clear_error();
                LinkState::Runner
            }
            Err(error) => self.missed(&error),
        }
    }

    fn clear_error(&self) {
        self.misses.store(0, Ordering::SeqCst);
        *self.error_slot() = None;
    }

    /// Mirror `page`, the runner's queue, with its runs and its claims,
    /// into the hub's; returns the entries the hub lacked.
    async fn mirror_page(
        &self,
        page: &RunnerPage,
        role: Role,
    ) -> Result<Vec<crate::entry::EntryId>, QueueError> {
        let entries = self.filled(page.entries.clone());
        let follow = (role == Role::Follower).then_some(&page.paused);
        let added = self
            .local
            .mirror_with_pause(entries, &page.owner, page.hold.clone(), follow)
            .await?;
        if let Err(error) = self.local.mirror_runs(&page.recent_runs, &page.owner).await {
            tracing::warn!(%error, "Could not mirror the merge queue runner's runs");
        }
        self.local.mirror_claims(page.claims.clone());
        Ok(added)
    }

    /// Finish each run the hub only mirrors that landed without the
    /// runner saying so ([`crate::MergeQueue::settle_landed_runs`], which logs
    /// each one).
    async fn settle_landed(&self, role: Role) {
        // A cloud follower learns results only from the fenced runner.
        // It has no local integrator login for remote target scans.
        if role == Role::Follower {
            return;
        }
        if let Err(error) = self.local.settle_landed_runs().await {
            tracing::warn!(%error, "Could not settle the runner's landed runs; tried again next poll");
        }
    }
}
