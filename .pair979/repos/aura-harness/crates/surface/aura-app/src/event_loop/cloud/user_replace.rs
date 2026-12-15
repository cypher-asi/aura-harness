//! The user's Replace machine, from an agent's menu or `/cloud replace`:
//! a coordinator's `cloud_replace` ([`super::replace`]) asked by the user.
//!
//! # Invariants
//!
//! - It is asked twice, as `/cloud destroy` is: the first ask checks what
//!   the loop knows (placed, owner, busy, moving, starting, rate limit)
//!   and says what a replace does; only a second ask within the
//!   confirmation window replaces ([`Confirm::Replace`]).
//! - It never accepts a loss: a machine holding uncommitted files or
//!   unpushed commits, or one that can't be read, refuses it, and the
//!   agent's chat lists what it holds. Nothing is destroyed then.
//! - Only the agent's chat hears of it; no channel is posted to.

use super::move_anyway::Confirm;
use super::replace::{begin_replace, facts_of};
use super::*;
use crate::cloud::hub::UnsavedWork;
use crate::event_loop::coordinator_view::machines::desk::{
    replace_refusal, ReplaceAnswer, ReplaceAsk, Replacer,
};
use tokio::sync::oneshot;

/// Most files, and most commits, a refusal lists.
const LISTED: usize = 20;

/// Replace machine for placed `agent`: warn on the first ask, replace on
/// the second.
pub(super) async fn handle(state: &mut LoopState<'_>, hub: &Arc<CloudHub>, agent: AgentId) {
    if let Some(why) = replace_refusal(&facts_of(state, hub, agent)) {
        state.cloud.shared.confirms.take(agent, Confirm::Replace);
        system(
            state,
            agent,
            format!("The machine was not replaced: {why}."),
        )
        .await;
        return;
    }
    if !state.cloud.shared.confirms.take(agent, Confirm::Replace) {
        warn(state, hub, agent).await;
        return;
    }
    let name = lock(&state.hub.registry)
        .find(agent)
        .map_or_else(|| agent.to_hex(), |found| found.display_name().into_owned());
    let (reply, answer) = oneshot::channel();
    let ask = ReplaceAsk {
        member: agent,
        member_name: name,
        by: Replacer::User,
        reason: "asked from its menu".to_string(),
        accept_loss: false,
        reply,
    };
    begin_replace(state, ask);
    let ui = AgentUi::new(state.commands.clone(), agent);
    tokio::spawn(async move {
        if let Ok(ReplaceAnswer::Refused { why, unsaved }) = answer.await {
            let note = refusal_note(&why, unsaved.as_ref());
            ui.send(UiCommand::ShowMessage(MessageData::new(
                MessageRole::System,
                note,
            )))
            .await;
        }
    });
}

/// The first ask: say what a replace does, and how to confirm it.
async fn warn(state: &LoopState<'_>, hub: &CloudHub, agent: AgentId) {
    let machine = hub.loss_without_copy(agent).map_or_else(
        || "its machine".to_string(),
        |(machine, _)| format!("machine {machine}"),
    );
    state.cloud.shared.confirms.warned(agent, Confirm::Replace);
    let note = format!(
        "This destroys {machine} and starts the agent on a fresh one, keeping its identity, \
         records and owed reports. It is refused while the machine holds uncommitted files or \
         unpushed commits, which are listed then. Pick Replace machine again, or run \
         `/cloud replace`, to confirm."
    );
    system(state, agent, note).await;
}

/// What the agent's chat says of a refused replace: why, and the files
/// and commits the machine holds when that is why.
pub(super) fn refusal_note(why: &str, unsaved: Option<&UnsavedWork>) -> String {
    let Some(work) = unsaved.filter(|work| !work.is_clean()) else {
        return format!("The machine was not replaced: {why}.");
    };
    if !work.checked {
        let unread = work.unchecked_why.as_deref().unwrap_or("it didn't answer");
        return format!(
            "Machine {} was not replaced: it couldn't be checked for unsaved work ({unread}), \
             so a replace might lose some. `/local` copies its work home if it can be reached.",
            work.machine
        );
    }
    let mut note = format!(
        "Machine {} was not replaced: it holds work a replace would lose.",
        work.machine
    );
    listed(&mut note, "Uncommitted files", &work.uncommitted);
    listed(&mut note, "Unpushed commits", &work.unpushed);
    note.push_str(
        "\n\nCommit and push it, or bring the agent home with `/local`, then replace again.",
    );
    note
}

/// Add `items` to `note` under `heading`, at most [`LISTED`] of them.
fn listed(note: &mut String, heading: &str, items: &[String]) {
    if items.is_empty() {
        return;
    }
    note.push_str(&format!("\n\n{heading} ({}):", items.len()));
    for item in items.iter().take(LISTED) {
        note.push_str(&format!("\n- {}", item.trim()));
    }
    let more = items.len().saturating_sub(LISTED);
    if more > 0 {
        note.push_str(&format!("\n- and {more} more"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(uncommitted: &[&str], unpushed: &[&str]) -> UnsavedWork {
        UnsavedWork {
            machine: "aura-rus37-1a2b".into(),
            checked: true,
            uncommitted: uncommitted.iter().map(ToString::to_string).collect(),
            unpushed: unpushed.iter().map(ToString::to_string).collect(),
            ..UnsavedWork::default()
        }
    }

    #[test]
    fn a_refusal_lists_the_uncommitted_files_and_unpushed_commits() {
        let held = work(
            &[" M src/lexer.rs", "?? notes.md"],
            &["a1b2c3d Fix escapes"],
        );
        let note = refusal_note("would lose work", Some(&held));
        for part in [
            "aura-rus37-1a2b",
            "Uncommitted files (2):",
            "- M src/lexer.rs",
            "- ?? notes.md",
            "Unpushed commits (1):",
            "- a1b2c3d Fix escapes",
        ] {
            assert!(note.contains(part), "{part}:\n{note}");
        }
    }

    #[test]
    fn a_long_list_is_cut_and_counted() {
        let files: Vec<String> = (0..25).map(|n| format!("?? f{n}")).collect();
        let files: Vec<&str> = files.iter().map(String::as_str).collect();
        let note = refusal_note("would lose work", Some(&work(&files, &[])));
        assert!(note.contains("Uncommitted files (25):"), "{note}");
        assert!(
            note.contains("- ?? f19") && !note.contains("- ?? f20"),
            "{note}"
        );
        assert!(note.contains("- and 5 more"), "{note}");
        assert!(!note.contains("Unpushed commits"), "{note}");
    }

    #[test]
    fn an_unread_machine_or_another_reason_says_why() {
        let unread = UnsavedWork {
            checked: false,
            unchecked_why: Some("ssh timed out".into()),
            ..work(&[], &[])
        };
        let note = refusal_note("unchecked", Some(&unread));
        assert!(note.contains("couldn't be checked") && note.contains("ssh timed out"));
        let busy = refusal_note("it is working; wait until its turn ends", None);
        assert_eq!(
            busy,
            "The machine was not replaced: it is working; wait until its turn ends."
        );
    }
}
