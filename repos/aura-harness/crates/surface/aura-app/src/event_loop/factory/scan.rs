//! The hub's scan of each repo's open PRs on GitHub, for pushes its
//! queue never heard of ([`aura_exec_merge_queue::scan`]): a PR pushed by
//! hand with plain git or `gh`, or from an old cloud machine whose push
//! result named no commits. It runs when a repo's queue opens and every
//! [`SCAN_EVERY`] after, one `gh pr list` per repo each time.
//!
//! - Each entry it adds gets the overlap scan a shipped push gets
//!   ([`super::overlap::scan`]): its files are recorded for the Queue
//!   tab's "Overlaps" and the overlap notices.
//! - A PR's owner is the agent whose code ends its branch
//!   (`aura/<slug>-<code>`), looked up in the registry, the code compared
//!   without case (`rus199` is `RUS199`). No such agent: the
//!   PR is skipped with a WARN; an owner is never guessed.
//! - A refused sign-in (401/403) is logged once per repo, with how to fix
//!   it; GitHub being unreachable is logged at DEBUG. Neither touches
//!   the processor, which goes on with what is queued.

use crate::event_loop::subagents::{lock, AgentHub};
use aura_exec_merge_queue::forge::{Forge, ForgeError};
use aura_exec_merge_queue::scan::{scan, ScanError};
use aura_exec_merge_queue::{Enqueued, MergeQueue, Origin};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

/// How often each repo's open PRs are scanned.
pub(super) const SCAN_EVERY: Duration = Duration::from_secs(5 * 60);

/// What one repo's scan needs.
pub(super) struct ScanJob {
    pub(super) hub: Arc<AgentHub>,
    pub(super) queue: MergeQueue,
    pub(super) forge: Arc<dyn Forge>,
    /// The repo's target, as it is at each scan
    pub(super) target: Arc<aura_exec_merge_queue::TargetFollower>,
    /// The repo's cloud runner: with one, the hub scans only while it
    /// holds the landing lease, and the runner scans otherwise
    pub(super) runner: Option<Arc<super::runner::RunnerHook>>,
}

/// Scan now, then every [`SCAN_EVERY`] until `quit`.
pub(super) async fn run(job: ScanJob, quit: CancellationToken) {
    let mut refused = false;
    loop {
        job.once(&mut refused).await;
        tokio::select! {
            () = quit.cancelled() => return,
            () = tokio::time::sleep(SCAN_EVERY) => {}
        }
    }
}

impl ScanJob {
    /// One scan, logging what it did. `refused` keeps a refused sign-in
    /// to one WARN until a scan succeeds again.
    async fn once(&self, refused: &mut bool) {
        let _admitted = if let Some(runner) = &self.runner {
            let Some(guard) = runner.scan_guard().await else {
                debug!("The cloud runner holds the landing lease; it scans GitHub's PRs");
                return;
            };
            Some(guard)
        } else {
            None
        };
        let owner = |code: &str| owner_of(&self.hub, code);
        let target = self.target.target();
        match scan(&self.queue, self.forge.as_ref(), &target, &owner).await {
            Ok(report) => {
                *refused = false;
                for (pr, enqueued) in &report.queued {
                    info!(pr = pr.number, entry = %enqueued.id(), "Queued a PR found on GitHub");
                    // As for a shipped push: record its files and warn
                    // the owners of work it overlaps.
                    if !matches!(enqueued, Enqueued::Duplicate(_)) {
                        super::overlap::scan(&self.hub, &self.queue, &target, enqueued.id()).await;
                    }
                }
                // And whether their merges would conflict, before their turn.
                if !report.queued.is_empty() {
                    super::conflicts::probe_queued(&self.hub, &self.queue, &target).await;
                }
                for (pr, why) in &report.skipped {
                    if why.starts_with("no agent has code") || why.ends_with("names no agent code")
                    {
                        warn!(pr = pr.number, %why, "An open PR was not queued: its owner is unknown");
                    } else {
                        debug!(pr = pr.number, %why, "An open PR was left alone");
                    }
                }
            }
            Err(ScanError::Forge(ForgeError::Unavailable(why))) => {
                debug!(%why, "GitHub's open PRs could not be read; trying again later");
            }
            Err(ScanError::Forge(why)) if !*refused => {
                *refused = true;
                warn!(%why, "GitHub's open PRs could not be read");
            }
            Err(ScanError::Forge(_)) => {}
            Err(ScanError::Queue(why)) => warn!(%why, "A PR found on GitHub could not be queued"),
        }
    }
}

/// The agent whose code is `code`, as its entries name it; `None` when no
/// agent has it.
pub(super) fn owner_of(hub: &AgentHub, code: &str) -> Option<Origin> {
    let agent = lock(&hub.registry)
        .agents()
        .iter()
        .filter(|agent| !agent.removed)
        .find(|agent| {
            agent
                .code
                .as_deref()
                .is_some_and(|known| known.eq_ignore_ascii_case(code))
        })
        .map(|agent| agent.agent_id())?;
    Some(super::service::origin_of(hub, agent))
}

/// What a queue entry calls its agent: its code (`RUS515`), which the
/// Queue tab, the merge's credit and the chat's outcome lines all show;
/// its name (`rust-engineer #515`) only when it has no code.
pub(super) fn owner_label(code: Option<&str>, name: &str) -> String {
    code.map(str::trim)
        .filter(|code| !code.is_empty())
        .unwrap_or(name)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::owner_label;

    #[test]
    fn an_owner_is_labelled_by_its_code_else_its_name() {
        let cases = [
            (Some("RUS515"), "rust-engineer #515", "RUS515"),
            (Some(" ENG30 "), "engineer #30", "ENG30"),
            (Some(""), "rust-engineer #7", "rust-engineer #7"),
            (None, "Agent 2", "Agent 2"),
        ];
        for (code, name, label) in cases {
            assert_eq!(owner_label(code, name), label, "{code:?} {name}");
        }
    }
}
