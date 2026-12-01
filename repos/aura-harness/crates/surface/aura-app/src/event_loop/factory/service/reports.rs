//! What the merge queue tells agents: how an entry ended, that it waits
//! on a hold, and that the target is broken.

use super::super::notes::{broken_target_prompt, failure_prompt, held_line, outcome_line, Named};
use super::super::repos::coordinators_on;
use super::{QueueService, RepoQueue};
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::handlers::system_message;
use crate::event_loop::notices::Notice;
use crate::event_loop::subagents::lock;
use aura_core_types::AgentId;
use aura_exec_merge_queue::{FailureKind, Hold, MergeEntry, MergeStatus, Origin};
use tracing::warn;

impl QueueService {
    /// Tell the agent that pushed `entry` how its merge ended: a line in
    /// its chat when it merged, a notice it acts on when it failed.
    pub(super) async fn send_back(&self, entry: &MergeEntry, target: &str) {
        let Some(agent) = entry
            .origin
            .agent
            .as_deref()
            .and_then(|hex| AgentId::from_hex(hex).ok())
        else {
            return;
        };
        let line = outcome_line(entry);
        if entry
            .failure
            .as_ref()
            .is_some_and(|failure| failure.kind == FailureKind::Cancelled)
        {
            AgentUi::new(self.commands.clone(), agent)
                .send(system_message(line))
                .await;
            return;
        }
        if entry.status == MergeStatus::Failed {
            let notice = Notice {
                to: agent,
                shown: line.clone(),
                prompt: failure_prompt(entry, target),
                inbox: None,
            };
            if self.hub.notices.send(notice).is_err() {
                warn!(%agent, "The loop is gone; a merge failure was not delivered");
            }
        } else {
            AgentUi::new(self.commands.clone(), agent)
                .send(system_message(line))
                .await;
        }
    }

    /// Tell the agent whose entry ran into `hold` that it waits, through
    /// no fault of its own.
    pub(super) async fn tell_held(&self, entry: &MergeEntry, hold: &Hold) {
        let agent = entry.origin.agent.as_deref();
        let Some(agent) = agent.and_then(|hex| AgentId::from_hex(hex).ok()) else {
            return;
        };
        AgentUi::new(self.commands.clone(), agent)
            .send(system_message(held_line(entry, hold)))
            .await;
    }

    /// Report the broken target `hold` names, once per tip: to the
    /// coordinator of each channel on the repo, and to the agents whose
    /// queue entries merged a suspect commit.
    pub(super) async fn report_broken(&self, repo_queue: &RepoQueue, hold: &Hold) {
        let tip = hold.target_tip.clone().unwrap_or_default();
        let common = repo_queue.queue.repo().common.display().to_string();
        let first = lock(&self.reported).insert(format!("{common}@{tip}"));
        if !first {
            return;
        }
        let entries = repo_queue.queue.entries().await;
        let merged_by = |sha: &str| {
            entries
                .iter()
                .find(|entry| entry.merged.as_deref() == Some(sha))
                .map(|entry| entry.origin.clone())
        };
        let origins: Vec<_> = hold.suspects.iter().map(|s| merged_by(&s.sha)).collect();
        let named = named_suspects(hold, &origins);
        let target = &repo_queue.target;
        let shown = format!("Merge queue: {target} is broken; {}", hold.reason);
        warn!(%target, %tip, "The merge queue found the target broken");
        let coordinators = coordinators_on(&self.hub, &repo_queue.queue.repo().common).await;
        let suspects = origins
            .iter()
            .flatten()
            .filter_map(|origin| origin.agent.as_deref())
            .filter_map(|hex| AgentId::from_hex(hex).ok());
        let mut told = Vec::new();
        for (to, to_suspect) in coordinators
            .into_iter()
            .map(|id| (id, false))
            .chain(suspects.map(|id| (id, true)))
        {
            if told.contains(&to) {
                continue;
            }
            told.push(to);
            let notice = Notice {
                to,
                shown: shown.clone(),
                prompt: broken_target_prompt(target, hold, &named, to_suspect),
                inbox: None,
            };
            if self.hub.notices.send(notice).is_err() {
                warn!(%to, "The loop is gone; a broken target was not reported");
            }
        }
    }
}

/// `hold`'s suspects, each with the agent whose entry merged it
/// (`origins`, in the same order).
fn named_suspects<'a>(hold: &'a Hold, origins: &[Option<Origin>]) -> Vec<Named<'a>> {
    hold.suspects
        .iter()
        .zip(origins)
        .map(|(suspect, origin)| Named {
            suspect,
            agent: origin.as_ref().map(|o| {
                o.agent_name
                    .clone()
                    .unwrap_or_else(|| "an agent".to_string())
            }),
        })
        .collect()
}
