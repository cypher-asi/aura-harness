//! The Files tree last shown for each project, so an agent shown for the
//! first time shows its project's files at once instead of an empty panel.
//!
//! Each agent works in a checkout of its own (a member's worktree, a
//! cloud machine's clone, the project folder), and keeps its own tree in
//! its view (see `agent_views`). An agent never shown has none: it gets a
//! stand-in copy of the tree its project last showed, folders open and
//! scroll included ([`SandboxTree::to_stand_in`]), which its own root
//! moves to its checkout when the session sends it. Agents of another
//! project, or of none, never borrow it: they wait for their own root.

use super::run_log::LOADING_DELAY;
use super::sandbox::SandboxTree;
use super::App;
use std::collections::HashMap;
use std::time::Instant;

/// What the FILES tab says while its tree is read, once that takes
/// longer than [`LOADING_DELAY`]; blank before, so a quick read shows no
/// message at all.
pub(crate) const LOADING_FILES: &str = "Loading files…";
/// [`LOADING_FILES`] for a tree of another machine.
pub(crate) const READING_MACHINE: &str = "Reading the machine's files…";

/// The Files tree last shown for each project, with its scroll, and how
/// long the tree on screen has waited for its files.
#[derive(Debug, Default)]
pub(crate) struct FilesTrees {
    /// By project id
    by_project: HashMap<String, (SandboxTree, usize)>,
    /// When the tree on screen started waiting for its files: the time
    /// of the first frame that drew it waiting, on the frame's clock
    waiting_since: Option<Instant>,
    /// Whether the frame that says it is loading was asked for
    said_loading: bool,
}

impl FilesTrees {
    /// The tree kept for `project`, with its scroll.
    fn get(&self, project: &str) -> Option<&(SandboxTree, usize)> {
        self.by_project.get(project)
    }

    /// The tree on screen is another, or waits anew.
    fn restart_wait(&mut self) {
        self.waiting_since = None;
        self.said_loading = false;
    }

    /// Whether the tree on screen has waited long enough by `now` to say
    /// it is loading. A `held` wait never has.
    fn waited_long(&self, held: bool, now: Instant) -> bool {
        !held
            && self
                .waiting_since
                .is_some_and(|since| now.saturating_duration_since(since) >= LOADING_DELAY)
    }
}

impl App {
    /// Id of the project `agent_id` works in: its row's, listed or
    /// archived, else its channel's. `None` for an agent of no project.
    pub(super) fn project_of_agent(&self, agent_id: &str) -> Option<String> {
        self.agents
            .iter()
            .chain(self.archived.items.iter())
            .find(|agent| agent.id == agent_id)
            .and_then(|agent| agent.project_id.clone())
            .or_else(|| self.channels.project_of(agent_id).map(str::to_string))
    }

    /// Keep `tree`, which `agent_id` just left on screen, as its
    /// project's. A stand-in, or a tree with nothing listed, is not kept.
    pub(super) fn keep_project_tree(&mut self, agent_id: &str, tree: &SandboxTree, scroll: usize) {
        if tree.is_stand_in() || tree.root().is_none() || tree.rows().is_empty() {
            return;
        }
        let Some(project) = self.project_of_agent(agent_id) else {
            return;
        };
        self.switching
            .files
            .by_project
            .insert(project, (tree.clone(), scroll));
    }

    /// Show `agent_id`, just put on screen, its project's tree while its
    /// own has no root yet.
    pub(super) fn bring_project_tree(&mut self, agent_id: &str) {
        self.switching.files.restart_wait();
        if self.sandbox.root().is_some() {
            return;
        }
        let Some(project) = self.project_of_agent(agent_id) else {
            return;
        };
        let Some((tree, scroll)) = self.switching.files.get(&project) else {
            return;
        };
        self.sandbox = tree.to_stand_in();
        self.side.sandbox_scroll = *scroll;
    }

    /// Whether the tree on screen has no rows because its files are not
    /// read yet: it has no root, or its machine has not listed it.
    fn files_loading(&self) -> bool {
        if self.sandbox.is_remote() {
            !self.machine_asleep() && self.sandbox.unlisted() == Some(None)
        } else {
            self.sandbox.root().is_none()
        }
    }

    /// The tree on screen is pointed at a new root and waits for it anew.
    pub(super) fn restart_files_wait(&mut self) {
        self.switching.files.restart_wait();
    }

    /// What the FILES tab says when its tree has no rows; `None` while it
    /// is blank. A tree whose files are being read is blank for
    /// [`LOADING_DELAY`], from the first frame it is drawn waiting, then
    /// says it is loading; it never says it is empty before it is read.
    ///
    /// The wait runs on the frame's clock ([`Self::frame_now`]), not the
    /// system's: a frame shows the same text however long it took to
    /// draw, and frames drawn at one time all show the same.
    pub(crate) fn files_empty_text(&mut self) -> Option<String> {
        if !self.files_loading() {
            self.switching.files.restart_wait();
            return Some(self.files_settled_text());
        }
        let (held, now) = (self.switching.waits_held, self.frame_now());
        let files = &mut self.switching.files;
        files.waiting_since.get_or_insert(now);
        if !files.waited_long(held, now) {
            return None;
        }
        let text = if self.sandbox.is_remote() {
            READING_MACHINE
        } else {
            LOADING_FILES
        };
        Some(text.to_string())
    }

    /// What a tree that is read and has no rows says.
    fn files_settled_text(&self) -> String {
        if !self.sandbox.is_remote() {
            return "The workspace is empty.".to_string();
        }
        if self.machine_asleep() {
            return "The machine is asleep; its files show when it wakes.".to_string();
        }
        match self.sandbox.unlisted() {
            Some(Some(reason)) => format!("Could not read the machine's files: {reason}"),
            _ => "The workspace is empty.".to_string(),
        }
    }

    /// Whether the FILES tab, blank while its files are read, is due to
    /// say it is loading: once, so the screen is drawn again for it. Asked
    /// between frames, so by the time the next frame would be drawn at
    /// ([`Self::next_frame_time`]).
    pub(super) fn take_files_loading_due(&mut self) -> bool {
        let (held, now) = (self.switching.waits_held, self.next_frame_time());
        let files = &mut self.switching.files;
        let due = !files.said_loading && files.waited_long(held, now);
        files.said_loading |= due;
        due
    }

    /// Have the tree on screen have waited `by` already, as if its first
    /// frame waiting were that long ago: for tests that mean to see what a
    /// wait that long shows without sleeping.
    #[doc(hidden)]
    pub fn backdate_files_wait(&mut self, by: std::time::Duration) {
        let now = self.frame_now();
        let files = &mut self.switching.files;
        let since = files.waiting_since.unwrap_or(now);
        files.waiting_since = Some(since.checked_sub(by).unwrap_or(since));
    }
}
