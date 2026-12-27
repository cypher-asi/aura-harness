//! Restoring a member's newest checkpoint when it starts on a new
//! machine or worktree, before its next turn (R3.1), and the note that
//! turn opens with (R3.2, R3.3).
//!
//! - A cloud member's machine is restored at the end of every placement
//!   (`cloud::placement::place_reported`), after every script the
//!   placement ran, while its move still holds its work.
//! - A member worktree here is restored before its first turn in each
//!   app run (`delivery::submit`), its work held meanwhile.
//!
//! The note waits, by member, until its next turn takes it: the prompt
//! of a cloud turn, the preamble of a local one.

use super::book::short;
use super::{lock, place_of, AgentHub, Place, CLOUD_LIMIT};
use aura_core_types::AgentId;
use aura_engine_cloud::{hub::CloudHub, BootReporter, BootStage};
use aura_exec_tools::git_tool::checkpoint::{Restore, RestoreState};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// The notes waiting for each member's next turn.
fn notes() -> &'static Mutex<HashMap<AgentId, String>> {
    static NOTES: OnceLock<Mutex<HashMap<AgentId, String>>> = OnceLock::new();
    NOTES.get_or_init(Mutex::default)
}

/// Restore `member`'s newest checkpoint on its cloud machine, and keep
/// the note for its next turn.
pub(crate) async fn restore_cloud(cloud: &CloudHub, member: AgentId) -> Restore {
    let restore = cloud.restore_work(member, CLOUD_LIMIT).await;
    settle(member, &restore, aura_core_types::time::now_ms());
    restore
}

/// Placement is already committed. Report a checkpoint problem separately.
pub(crate) async fn restore_reported(
    cloud: &CloudHub,
    member: AgentId,
    boot: &BootReporter,
) -> Option<&'static str> {
    let step = boot.step(BootStage::RestoreWork);
    step.waiting("Checking for a saved checkpoint", Some(CLOUD_LIMIT));
    let warning = match restore_cloud(cloud, member).await.state {
        RestoreState::Failed => {
            "The checkpoint could not be restored. Check the saved work before continuing."
        }
        RestoreState::RefusedDirty => {
            "The VM has local changes. Its checkpoint was left untouched."
        }
        RestoreState::NoCheckpoint => {
            step.skip("No saved checkpoint");
            return None;
        }
        _ => {
            step.finish();
            return None;
        }
    };
    step.skip(warning);
    Some(warning)
}

/// The worktree of `member` to restore before its turn: a member
/// worktree here not checked yet in this app run. Marks it checked.
pub(crate) fn local_to_restore(hub: &AgentHub, member: AgentId) -> Option<PathBuf> {
    let Some(Place::Local(root)) = place_of(hub, member) else {
        return None;
    };
    let first = lock(&hub.coordinated.checkpoints.restored).insert(member);
    // Without an origin there is nowhere it could have been saved.
    (first && crate::isolation::member::has_origin(&root)).then_some(root)
}

/// Restore `member`'s newest checkpoint into its worktree `root`, and
/// keep the note for its next turn.
pub(crate) async fn restore_local(root: &Path, member: AgentId) {
    let restore = aura_exec_tools::git_tool::checkpoint::restore(root, &member.to_hex()).await;
    settle(member, &restore, aura_core_types::time::now_ms());
}

/// Log `restore` of `member` (R8) and keep its note, if it has one.
pub(crate) fn settle(member: AgentId, restore: &Restore, now_ms: u64) {
    tracing::info!(
        member = %member.to_hex(), state = ?restore.state,
        sha = restore.sha.as_deref().unwrap_or("-"), head = restore.head.as_deref().unwrap_or("-"),
        replaced = restore.replaced.as_deref().unwrap_or("-"), message = %restore.message,
        "Restore of a member's checkpoint"
    );
    if let Some(note) = note_of(restore, now_ms) {
        lock(notes()).insert(member, note);
    }
}

/// The note `member`'s next turn opens with, taken.
pub(crate) fn take_note(member: AgentId) -> Option<String> {
    lock(notes()).remove(&member)
}

/// What the member is told of `restore`, read at `now_ms`; `None` when
/// nothing changed in its workspace.
pub(crate) fn note_of(restore: &Restore, now_ms: u64) -> Option<String> {
    let sha = restore.sha.as_deref().map_or("?", short);
    let when = restore.at_ms.map_or_else(String::new, |at| {
        format!(" taken {} min ago", now_ms.saturating_sub(at) / 60_000)
    });
    match restore.state {
        RestoreState::Restored => Some(restored_note(restore, sha, &when)),
        RestoreState::Failed if restore.sha.is_some() => Some(format!(
            "<work_restored>\nA checkpoint of your unshipped work exists (checkpoint {sha}{when}), but it \
             couldn't be restored here: {}. Don't redo that work blindly: ask your coordinator \
             to recover it.\n</work_restored>",
            restore.message
        )),
        _ => None,
    }
}

fn restored_note(restore: &Restore, sha: &str, when: &str) -> String {
    let branch = restore.branch.as_deref().unwrap_or("?");
    let head = restore.head.as_deref().map_or("?", short);
    let mut note = format!(
        "<work_restored>\nYour unshipped work was restored on this machine from checkpoint {sha}{when}: \
         branch {branch} at {head}, with {} commit(s) not on origin and {} uncommitted file(s)",
        restore.ahead.len(),
        restore.files.len()
    );
    if !restore.files.is_empty() {
        let files: Vec<&str> = restore.files.iter().take(20).map(String::as_str).collect();
        note.push_str(&format!(" ({})", files.join(", ")));
    }
    note.push_str(". ");
    if let Some(replaced) = restore
        .replaced
        .as_deref()
        .filter(|r| Some(*r) != restore.head.as_deref())
    {
        note.push_str(&format!(
            "The workspace was at {} before; the checkpoint is newer, so it wins. ",
            short(replaced)
        ));
    }
    if let Some(displaced) = &restore.displaced {
        note.push_str(&format!(
            "Local commits nothing else held are kept at {displaced}. "
        ));
    }
    note.push_str("Check `git status` and `git log` and carry on from there.\n</work_restored>");
    note
}
