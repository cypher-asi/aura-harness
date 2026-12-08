//! Before a PR landing, poll every tested revision in the same round. A
//! pending result never grants permission to push, even if it disappears.
//! GitHub has no “all checks registered” event. Give providers a bounded
//! registration window even when the first snapshot is empty or green;
//! repositories without CI can then proceed after repeated empty reads.

use super::pull_request::forge_stop;
use super::{GitIntegrator, Step, Stop};
use crate::forge::{Forge, RevisionChecks};
use crate::report::FailureKind;
use std::time::Duration;
use tokio::time::{sleep, timeout, Instant};

struct Revision<'a> {
    number: u64,
    head: &'a str,
    seen_checks: bool,
    first_read: Option<Instant>,
}

impl Revision<'_> {
    async fn ready(&mut self, forge: &dyn Forge, base: &str, grace: Duration) -> Step<bool> {
        let checks = forge
            .revision_checks(self.number, self.head, base)
            .await
            .map_err(forge_stop)?;
        let settled = grace.is_zero()
            || self
                .first_read
                .is_some_and(|first| first.elapsed() >= grace);
        self.first_read.get_or_insert_with(Instant::now);
        match checks {
            RevisionChecks::Registering => {
                // A missing test merge doesn't erase CI observed on this head.
                self.first_read = None;
                Ok(false)
            }
            RevisionChecks::HeadMoved => Err(Stop::Moved),
            RevisionChecks::Failed(name) => Err(Stop::fail(
                FailureKind::Check,
                format!(
                    "GitHub check {name} failed on PR #{} at {}",
                    self.number, self.head
                ),
            )),
            RevisionChecks::Empty => Ok(settled && !self.seen_checks),
            RevisionChecks::Passed => {
                self.seen_checks = true;
                Ok(settled)
            }
            RevisionChecks::Pending(name) => {
                self.seen_checks = true;
                tracing::debug!(pr = self.number, check = %name, "Waiting for GitHub check");
                Ok(false)
            }
        }
    }
}

impl GitIntegrator {
    pub(super) async fn wait_for_checks<'a>(
        &self,
        forge: &dyn Forge,
        base: &str,
        heads: impl IntoIterator<Item = (u64, &'a str)> + Send,
    ) -> Step<()> {
        let mut revisions: Vec<_> = heads
            .into_iter()
            .map(|(number, head)| Revision {
                number,
                head,
                seen_checks: false,
                first_read: None,
            })
            .collect();
        let grace = self.config.github_check_grace;
        let wait = async {
            loop {
                let mut ready = true;
                for revision in &mut revisions {
                    ready &= revision.ready(forge, base, grace).await?;
                }
                if ready {
                    return Ok(());
                }
                sleep(self.config.github_check_interval).await;
            }
        };
        timeout(self.config.check_timeout, wait)
            .await
            .map_err(|_| {
                Stop::fail(
                    FailureKind::Check,
                    "Timed out waiting for GitHub checks; nothing landed",
                )
            })?
    }
}
