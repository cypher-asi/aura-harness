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
use aura_engine_cloud::hub::CheckpointResult;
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
pub(crate) fn verify_finished(state: &LoopState<'_>, agent: AgentId, subtree: &[AgentId]) -> bool {
    let members = checkable(&state.hub, subtree);
    if members.is_empty() {
        return false;
    }
    let job = Job {
        hub: Arc::clone(&state.hub),
        commands: state.commands.clone(),
        agent,
    };
    let Some(ticket) = state.hub.factory_flows.begin_check(agent, members.clone()) else {
        return true;
    };
    tokio::spawn(job.verify_then_archive(ticket, members));
    true
}

pub(crate) fn checkable(hub: &AgentHub, subtree: &[AgentId]) -> Vec<AgentId> {
    subtree
        .iter()
        .copied()
        .filter(|&id| place_of(hub, id).is_some())
        .collect()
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

    async fn verify_then_archive(self, ticket: u64, members: Vec<AgentId>) {
        for member in members {
            let result = checkpoint_member(&self.hub, member, Why::Finished, true).await;
            match self
                .hub
                .coordinated
                .checkpoints
                .finished(member, result.as_ref())
            {
                Finished::Archive => continue,
                Finished::Retain(reason) => {
                    // A skipped or unreadable workspace is not an unsaved
                    // change. Retry verification, never the archive itself.
                    let retry = retry_unread(result.as_ref());
                    if self
                        .hub
                        .factory_flows
                        .end_check(self.agent, ticket, retry)
                        .is_some()
                    {
                        if let Some(reason) = reason {
                            self.tell_coordinator(&format!("{}: {reason}", member.to_hex()))
                                .await;
                        }
                    }
                    return;
                }
            }
        }
        self.archive(MemberAction::ArchiveFinished(ticket)).await;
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

#[derive(Debug, PartialEq, Eq)]
enum Finished {
    Archive,
    Retain(Option<String>),
}

impl super::Checkpoints {
    fn finished(&self, member: AgentId, result: Option<&CheckpointResult>) -> Finished {
        let reason = retention_reason(result);
        let mut last = lock(&self.finish_notices);
        match reason {
            None => {
                last.remove(&member);
                Finished::Archive
            }
            Some(text) if last.get(&member) == Some(&text) => Finished::Retain(None),
            Some(text) => {
                last.insert(member, text.clone());
                Finished::Retain(Some(text))
            }
        }
    }
}

fn retry_unread(result: Option<&CheckpointResult>) -> bool {
    match result {
        None => true,
        Some(Err(failed)) => failed.branch.is_none() && !failed.has_work(),
        Some(Ok(_)) => false,
    }
}

/// No notice (and automatic archive) only when the check found no local work.
fn retention_reason(result: Option<&CheckpointResult>) -> Option<String> {
    let saved = match result {
        None => {
            return Some(
                "Task reported done; member retained because the workspace check was skipped."
                    .into(),
            )
        }
        Some(Err(failed)) if failed.branch.is_some() && !failed.has_work() => return None,
        Some(Err(failed)) => {
            return Some(format!(
                "Task reported done; member retained: {}.",
                unsaved_text(failed)
            ))
        }
        Some(Ok(saved)) => saved,
    };
    let mut remaining = Vec::new();
    if !saved.ahead.is_empty() {
        remaining.push(format!("{} unpushed commit(s)", saved.ahead.len()));
    }
    describe_files(&saved.dirty, &mut remaining);
    if !saved.skipped.is_empty() {
        remaining.push(format!(
            "{} file(s) excluded from the checkpoint",
            saved.skipped.len()
        ));
    }
    (!remaining.is_empty()).then(|| format!(
        "Task reported done; member retained: {} on {} (checkpoint {}). Review this work separately from any branch landing.",
        remaining.join(", "), saved.branch, super::book::short(&saved.sha)
    ))
}

/// A push carries commits, not the working tree. Recognizing a plan path
/// only changes its label: plans can contain authored work and unknown
/// siblings in the same folder must never be treated as generated.
fn describe_files(status: &[String], remaining: &mut Vec<String>) {
    let mut plans = 0;
    let mut untracked = 0;
    let mut tracked = 0;
    for line in status {
        match line.strip_prefix("?? ") {
            Some(path) if is_working_plan(path) => plans += 1,
            Some(_) => untracked += 1,
            None => tracked += 1,
        }
    }
    if tracked > 0 {
        remaining.push(format!("{tracked} uncommitted file(s)"));
    }
    if untracked > 0 {
        remaining.push(format!("{untracked} untracked item(s)"));
    }
    if plans > 0 {
        remaining.push(format!("{plans} untracked working-plan file(s)"));
    }
}

fn is_working_plan(path: &str) -> bool {
    // Plans may be written at a nested project's root.
    let path = path
        .rfind("/.aura/plans/")
        .map_or(path, |at| &path[at + 1..]);
    aura_exec_tools::plan_tools::is_plan_path(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_exec_tools::git_tool::checkpoint::{FailKind, Failed, Saved};

    #[test]
    fn eng75_push_does_not_clear_untracked_work() {
        let mut saved = Saved {
            ahead: vec!["5d48480 task".into()],
            dirty: vec![
                "?? app/.aura/plans/task.plan.md".into(),
                "?? app/.aura/plans/notes".into(),
            ],
            ..Saved::default()
        };
        let reason = |saved: &Saved| retention_reason(Some(&Ok(saved.clone()))).unwrap();
        let before = reason(&saved);
        assert!(before.contains("1 unpushed commit"));
        saved.ahead.clear();
        let after = reason(&saved);
        assert!(!after.contains("unpushed commit"));
        for note in [&before, &after] {
            assert!(note.contains("1 untracked working-plan file"));
            assert!(note.contains("1 untracked item"));
        }
        // Older nodes may report only the folder: it has unknown contents.
        saved.dirty = vec!["?? .aura/plans/".into()];
        assert!(reason(&saved).contains("1 untracked item"));
    }

    #[test]
    fn finished_member_retains_checkpoint_only_work_without_repeating_the_notice() {
        let checks = super::super::Checkpoints::default();
        let member = AgentId::new([73; 32]);
        let changed = Ok(Saved {
            branch: "aura/task".into(),
            head: "02adadc".into(),
            sha: "d6807bda".into(),
            dirty: vec![" M README".into()],
            ..Saved::default()
        });
        let first = checks.finished(member, Some(&changed));
        assert!(
            matches!(&first, Finished::Retain(Some(note)) if note.contains("1 uncommitted file") && note.contains("d6807bda") && !note.contains("unpushed commit"))
        );
        assert_eq!(
            checks.finished(member, Some(&changed)),
            Finished::Retain(None)
        );
        let ahead = Ok(Saved {
            ahead: vec!["c1 work".into()],
            ..Saved::default()
        });
        assert!(
            matches!(checks.finished(member, Some(&ahead)), Finished::Retain(Some(note)) if note.contains("1 unpushed commit"))
        );
        assert_eq!(
            checks.finished(member, Some(&Ok(Saved::default()))),
            Finished::Archive
        );
        assert_eq!(checks.finished(member, Some(&changed)), first);
    }

    #[test]
    fn skipped_unread_or_partially_saved_workspace_is_not_archived() {
        let checks = super::super::Checkpoints::default();
        let member = AgentId::new([73; 32]);
        let unread = Err(Failed::new(FailKind::Network, "offline"));
        let skipped = Ok(Saved {
            skipped: vec!["large.bin".into()],
            ..Saved::default()
        });
        assert!(super::retry_unread(None));
        assert!(super::retry_unread(Some(&unread)));
        assert!(!super::retry_unread(Some(&skipped)));
        for result in [None, Some(&unread), Some(&skipped)] {
            assert!(matches!(
                checks.finished(member, result),
                Finished::Retain(Some(_))
            ));
        }
    }
}
