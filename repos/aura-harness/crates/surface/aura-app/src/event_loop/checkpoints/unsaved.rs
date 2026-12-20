//! What an archive couldn't save (`docs/unshipped-work.md`, R2.2).
//!
//! ## Invariants
//!
//! - An archive never waits for a person: its members' work is
//!   checkpointed first ([`save_before_archive`]) and the archive goes
//!   ahead whatever came of it.
//! - Nothing is lost silently: work no checkpoint holds is named to
//!   whoever archived, in the member's chat and in its channel
//!   ([`show`]), and written to its app log by the guard (R8).

use super::guard::Passed;
use super::{book, guard, place_of, unsaved_text, Place, Transition};
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::handlers::system_message;
use crate::event_loop::notices::Notice;
use crate::event_loop::subagents::AgentHub;
use aura_core_types::AgentId;
use aura_exec_tools::git_tool::checkpoint::Saved;

/// Where work an archive couldn't save still is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Held {
    /// The member's worktree on this computer, which archiving keeps
    Worktree,
    /// Its cloud machine, which the archive copies home next
    Machine(String),
}

/// Work of a member that its archive goes ahead without on the remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unsaved {
    /// What isn't on the remote, and why
    pub(crate) what: String,
    /// Where it still is
    pub(crate) held: Held,
}

impl Unsaved {
    /// What isn't saved and where it still is, for whoever archived.
    pub(crate) fn sentence(&self) -> String {
        let held = match &self.held {
            Held::Worktree => "It stays in its worktree and on its branch on this computer: \
                 unarchiving it or `recover_work` brings it back"
                .to_string(),
            Held::Machine(machine) => format!(
                "Its machine {machine} is copied home next; its chat and the channel say so \
                 if that fails too"
            ),
        };
        format!("{}. {held}.", self.what)
    }

    /// What the member's chat and its channel say once it is archived.
    pub(crate) fn note(&self) -> String {
        format!("Archived with work not saved: {}", self.sentence())
    }
}

/// Checkpoint `member` before it is archived. Returns what the archive
/// goes ahead without; `None` when its work is on the remote, it held
/// nothing to lose, or its work isn't checkpointed at all.
pub(crate) async fn save_before_archive(hub: &AgentHub, member: AgentId) -> Option<Unsaved> {
    let held = match place_of(hub, member)? {
        Place::Local(_) => Held::Worktree,
        Place::Cloud(cloud) => {
            let machine = cloud.loss_without_copy(member).map(|(machine, _)| machine);
            Held::Machine(machine.unwrap_or_else(|| "(unknown)".to_string()))
        }
    };
    // The archive is the decision: nothing is asked, so the guard always
    // lets it go and logs what it went ahead without.
    let what = match guard(hub, member, Transition::Archive, true).await {
        Ok(Passed::LossAccepted(failed)) => unsaved_text(&failed),
        Ok(Passed::Saved(saved)) => left_out(&saved)?,
        Ok(Passed::NotChecked | Passed::NothingToLose) | Err(_) => return None,
    };
    Some(Unsaved { what, held })
}

/// What confirmed checkpoint `saved` left out, for its size or because
/// the remote refused it, if anything.
pub(super) fn left_out(saved: &Saved) -> Option<String> {
    if saved.skipped.is_empty() {
        return None;
    }
    let shown: Vec<&str> = saved.skipped.iter().take(10).map(String::as_str).collect();
    let more = saved.skipped.len() - shown.len();
    let tail = if more > 0 {
        format!(", and {more} more")
    } else {
        String::new()
    };
    Some(format!(
        "its checkpoint {} left out {} untracked file(s): {}{tail}",
        book::short(&saved.sha),
        saved.skipped.len(),
        shown.join("; ")
    ))
}

/// Say `text` in `member`'s chat.
pub(crate) async fn say(hub: &AgentHub, member: AgentId, text: &str) {
    AgentUi::new(hub.commands().clone(), member)
        .send(system_message(text.to_string()))
        .await;
}

/// Say `text` where the user sees it: in `member`'s chat, and as a post
/// of `member` in its channel.
pub(crate) async fn show(hub: &AgentHub, member: AgentId, text: &str) {
    say(hub, member, text).await;
    post(hub, member, text).await;
}

/// Post `text` in `member`'s channel, under its name. Returns the
/// channel's coordinator; `None` for an agent in no channel.
async fn post(hub: &AgentHub, member: AgentId, text: &str) -> Option<AgentId> {
    let (channel, coordinator, _) = crate::event_loop::inbox::member_channel(hub, member)?;
    let from = (coordinator, member);
    crate::event_loop::channels::post_from_member(hub, &channel, from, text.to_string()).await;
    Some(coordinator)
}

/// Post `text` in `member`'s channel and tell its coordinator too: for
/// what happens once the archive that caused it has answered. The
/// member's own chat is the caller's to tell.
pub(crate) async fn tell_coordinator(hub: &AgentHub, member: AgentId, text: &str) {
    let Some(coordinator) = post(hub, member, text).await else {
        return;
    };
    let name = crate::event_loop::subagents::lock(&hub.registry)
        .find(member)
        .map_or_else(
            || member.to_hex(),
            |agent| agent.display_name().into_owned(),
        );
    let line = format!("{name}, archived: {text}");
    let notice = Notice {
        prompt: line.clone(),
        ..Notice::line(coordinator, line)
    };
    if hub.notices.send(notice).is_err() {
        tracing::warn!(member = %member.to_hex(), "The loop is gone; an archive's unsaved work was not told");
    }
}
