//! What the merge queue tells agents: how an entry ended, that it waits
//! on a hold, that the target is broken, and that the queue holds on a
//! cause several branches share. A failure, a broken target and a shared
//! cause are urgent, each on its own topic, so one of each waits in an
//! agent's queue ([`crate::event_loop::notices::Notice::topic`]).

use super::super::conflicts::entry_topic;
use super::super::notes::{
    broken_target_prompt, failure_prompt, held_line, outcome_line, systemic_prompt, Named,
};
use super::super::repos::coordinators_on;
use super::{QueueService, RepoQueue};
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::handlers::system_message;
use crate::event_loop::notices::Notice;
use crate::event_loop::subagents::lock;
use aura_core_types::AgentId;
use aura_exec_merge_queue::{
    waits_on, FailureKind, Hold, HoldKind, MergeEntry, MergeStatus, Origin,
};
use tracing::warn;

impl QueueService {
    /// Tell the agent that pushed `entry` how its merge ended: an urgent
    /// notice it acts on when it failed, else a line in its chat. Either
    /// is on the branch's topic ([`entry_topic`]): a failure takes the
    /// place of a conflict warning still waiting, and a landing or a
    /// cancel drops what waits, which is over.
    pub(super) fn send_back(&self, entry: &MergeEntry, target: &str) {
        let Some(agent) = entry
            .origin
            .agent
            .as_deref()
            .and_then(|hex| AgentId::from_hex(hex).ok())
        else {
            return;
        };
        let cancelled = entry
            .failure
            .as_ref()
            .is_some_and(|failure| failure.kind == FailureKind::Cancelled);
        let failed = entry.status == MergeStatus::Failed && !cancelled;
        // The channel hears how a member's work ended, under its name.
        crate::event_loop::channels::surface::merge_post(&self.hub, agent, entry, target);
        let notice = Notice {
            to: agent,
            shown: outcome_line(entry),
            prompt: if failed {
                failure_prompt(entry, target)
            } else {
                String::new()
            },
            inbox: None,
            topic: Some(entry_topic(&entry.branch)),
            urgent: failed,
        };
        if self.hub.notices.send(notice).is_err() {
            warn!(%agent, "The loop is gone; how a merge ended was not delivered");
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

    /// Report `hold` to whoever fixes it: a broken target to the
    /// coordinators and suspects, a systemic hold to the coordinators.
    pub(super) async fn report_hold(&self, repo_queue: &RepoQueue, hold: &Hold) {
        match hold.kind {
            HoldKind::TargetBroken => self.report_broken(repo_queue, hold).await,
            HoldKind::Systemic => self.report_systemic(repo_queue, hold).await,
            _ => {}
        }
    }

    /// Report the systemic `hold`, once per hold, to the coordinator of
    /// each channel on the repo, so one owner takes its cause.
    async fn report_systemic(&self, repo_queue: &RepoQueue, hold: &Hold) {
        let common = repo_queue.queue.repo().common.display().to_string();
        let first = lock(&self.reported).insert(format!("{common}@systemic@{}", hold.since));
        if !first {
            return;
        }
        let waiting: Vec<MergeEntry> = repo_queue
            .queue
            .entries()
            .await
            .into_iter()
            .filter(|entry| waits_on(entry, hold))
            .collect();
        let target = &repo_queue.target();
        warn!(%target, reason = %hold.reason, "The merge queue holds on a shared cause");
        let shown = format!(
            "Merge queue: {target} holds on a shared cause; {}",
            hold.reason
        );
        for to in coordinators_on(&self.hub, repo_queue.key()).await {
            let notice = Notice {
                to,
                shown: shown.clone(),
                prompt: systemic_prompt(target, hold, &waiting),
                inbox: None,
                topic: Some(format!("systemic:{common}:{target}")),
                urgent: true,
            };
            if self.hub.notices.send(notice).is_err() {
                warn!(%to, "The loop is gone; a systemic hold was not reported");
            }
        }
    }

    /// Report the broken target `hold` names, once per tip: to the
    /// coordinator of each channel on the repo, and to the agents whose
    /// queue entries merged a suspect commit.
    async fn report_broken(&self, repo_queue: &RepoQueue, hold: &Hold) {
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
        let target = &repo_queue.target();
        let shown = format!("Merge queue: {target} is broken; {}", hold.reason);
        let topic = format!("broken-target:{common}:{target}");
        warn!(%target, %tip, "The merge queue found the target broken");
        let coordinators = coordinators_on(&self.hub, repo_queue.key()).await;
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
                topic: Some(topic.clone()),
                urgent: true,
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
