//! Archiving members only once their work is on the remote: the user's
//! `/archive` ([`hold`]) and a member that says its task is done
//! ([`verify_finished`], R4.3). Both check on a task of their own and
//! hand the archive back to the loop through the members desk, as the
//! app's own [`MemberAction::ArchiveChecked`] and
//! [`MemberAction::ArchiveFinished`].

use super::{
    checkpoint_member, guard, place_of, service::is_working, unsaved_text, Transition, Why,
};
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::coordinator_view::members::{MemberAction, MemberAsk};
use crate::event_loop::handlers::system_message;
use crate::event_loop::subagents::{lock, AgentHub};
use crate::event_loop::LoopState;
use aura_core_types::AgentId;
use aura_exec_tools::git_tool::checkpoint::Saved;
use aura_ui::UiCommand;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

/// How long after a refused `/archive` asking again archives anyway.
const CONFIRM_WITHIN: Duration = Duration::from_secs(10 * 60);

/// The user's `/archive` of `agent`, `subtree` being it and the agents
/// under it: `None` to archive now (no member work at stake, all of it
/// confirmed saved, or asked again after a refusal); else what to tell the
/// user while its members' work is checkpointed on a task, which archives
/// it once saved, or says why not.
pub(crate) fn hold(
    state: &LoopState<'_>,
    agent: AgentId,
    subtree: &[AgentId],
    name: &str,
) -> Option<String> {
    let hub = &state.hub;
    let members: Vec<AgentId> = subtree
        .iter()
        .copied()
        .filter(|&id| place_of(hub, id).is_some())
        .collect();
    if members.is_empty() {
        return None;
    }
    let book = &hub.coordinated.checkpoints.book;
    if take_confirm(hub, agent) {
        for &member in &members {
            log_accepted_archive(member, book.entry(member).as_ref());
        }
        return None;
    }
    if members
        .iter()
        .all(|&id| book.covered(id) && !is_working(hub, id))
    {
        return None;
    }
    let job = Job {
        hub: Arc::clone(hub),
        commands: state.commands.clone(),
        agent,
    };
    tokio::spawn(job.guard_then_archive(members));
    Some(format!(
        "Saving {name}'s work to the remote before archiving it…"
    ))
}

/// Write the user's second `/archive` of `member`, which accepts losing
/// its unsaved work, to the app log with the last tip and counts the
/// book read (R8).
pub(crate) fn log_accepted_archive(member: AgentId, entry: Option<&super::book::WorkEntry>) {
    let head = entry.and_then(|entry| entry.head.as_deref()).unwrap_or("-");
    let ahead = entry.map_or(0, |entry| entry.ahead);
    let dirty = entry.map_or(0, |entry| entry.dirty);
    tracing::warn!(
        member = %member.to_hex(), transition = "archive", head, ahead, dirty,
        "accept_loss: the user archives a member whose work couldn't be saved"
    );
}

/// Whether `agent`'s `/archive` was refused within [`CONFIRM_WITHIN`];
/// forgets it.
fn take_confirm(hub: &AgentHub, agent: AgentId) -> bool {
    let warned = lock(&hub.coordinated.checkpoints.archive_confirms).remove(&agent);
    warned.is_some_and(|at| at.elapsed() <= CONFIRM_WITHIN)
}

/// After a turn of `agent`, which says its task is done: check on a task
/// that its work is on the remote, then archive it or tell its
/// coordinator why not. Returns whether it was taken up (its work is
/// checkpointed); else the caller archives it now.
pub(crate) fn verify_finished(state: &LoopState<'_>, agent: AgentId) -> bool {
    if place_of(&state.hub, agent).is_none() {
        return false;
    }
    let job = Job {
        hub: Arc::clone(&state.hub),
        commands: state.commands.clone(),
        agent,
    };
    tokio::spawn(job.verify_then_archive());
    true
}

struct Job {
    hub: Arc<AgentHub>,
    commands: mpsc::Sender<UiCommand>,
    agent: AgentId,
}

impl Job {
    async fn guard_then_archive(self, members: Vec<AgentId>) {
        for member in members {
            if let Err(blocked) = guard(&self.hub, member, Transition::Archive, false).await {
                lock(&self.hub.coordinated.checkpoints.archive_confirms)
                    .insert(self.agent, Instant::now());
                let text = format!(
                    "Not archived: {}. Its work stays where it is. Run `/archive` again within 10 \
                     minutes to archive it anyway.",
                    unsaved_text(&blocked.failed)
                );
                self.say(text).await;
                return;
            }
        }
        self.archive(MemberAction::ArchiveChecked).await;
    }

    async fn verify_then_archive(self) {
        let result = checkpoint_member(&self.hub, self.agent, Why::Finished, true).await;
        match result {
            Some(Ok(saved)) if saved.ahead.is_empty() && saved.dirty.is_empty() => {}
            Some(Ok(saved)) => return self.tell_coordinator(&not_shipped(&saved)).await,
            Some(Err(failed)) if failed.branch.is_some() && !failed.has_work() => {}
            Some(Err(failed)) => {
                let text = format!(
                    "I reported my task done, but Aura found work of mine that isn't on origin \
                     and couldn't save it: {}. I stay a member until that is shipped.",
                    unsaved_text(&failed).trim_start_matches("its work couldn't be saved ")
                );
                return self.tell_coordinator(&text).await;
            }
            None => {}
        }
        self.archive(MemberAction::ArchiveFinished).await;
    }

    /// Hand the archive back to the loop; say why when it refuses.
    async fn archive(&self, action: MemberAction) {
        let (reply, answer) = oneshot::channel();
        let ask = MemberAsk {
            action,
            by: self.agent,
            members: vec![self.agent],
            reason: None,
            reply,
        };
        if !self.hub.coordinated.members.ask(ask) {
            return;
        }
        if let Ok(outcomes) = answer.await {
            if let Some(Err(why)) = outcomes.into_iter().next() {
                self.say(format!("Not archived: {why}")).await;
            }
        }
    }

    async fn say(&self, text: String) {
        AgentUi::new(self.commands.clone(), self.agent)
            .send(system_message(text))
            .await;
    }

    /// Tell the member's coordinator `text`, in their channel, as the member.
    async fn tell_coordinator(&self, text: &str) {
        tracing::warn!(member = %self.agent.to_hex(), %text, "A member reported its task done with work not on origin");
        let Some((channel, coordinator, _)) =
            crate::event_loop::inbox::member_channel(&self.hub, self.agent)
        else {
            return;
        };
        let author = (self.agent, vec![coordinator]);
        crate::event_loop::channels::post_note(
            &self.hub,
            &self.commands,
            &channel,
            author,
            text.to_string(),
        )
        .await;
    }
}

/// What a member that says it is done is told of work Aura found not on
/// origin, though saved in `saved`.
fn not_shipped(saved: &Saved) -> String {
    format!(
        "I reported my task done, but Aura found {} commit(s) and {} changed file(s) on my branch \
         {} that aren't on origin. They are saved in checkpoint {} (refs/aura/wip), not shipped; \
         I stay a member until they are shipped or dropped.",
        saved.ahead.len(),
        saved.dirty.len(),
        saved.branch,
        super::book::short(&saved.sha)
    )
}
