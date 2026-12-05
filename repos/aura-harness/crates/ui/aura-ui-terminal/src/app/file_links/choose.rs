//! A file link whose path means more than its plain reading: the lookup
//! waiting on the list of files ([`FileIndex`]), and the menu of the
//! files it may mean, from which the user picks one.
//!
//! Both remember the folder they looked in. One that is no longer the
//! folder a link of the agent on screen is looked up in (another agent
//! came on screen) opens nothing, so a late answer never opens a file of
//! another agent's workspace.

use super::index::{FileIndex, Lookup};
use super::resolve::Found;
use super::FileTarget;
use crate::app::dropdown::DropdownKind;
use crate::app::{App, NotificationType};
use crate::components::Dropdown;
use ratatui::layout::{Position, Rect};
use std::path::{Path, PathBuf};

/// Most files the menu of a link's files lists.
pub(crate) const MAX_CHOICES: usize = 12;

/// The lookups of file links, kept between clicks.
#[derive(Debug, Default)]
pub(crate) struct FileLinkState {
    /// The files of the last folder looked in
    pub(super) index: FileIndex,
    /// A link waiting for the list of files
    waiting: Option<Wait>,
    /// The files the menu on screen offers
    choices: Option<Choices>,
    /// The cell of the link just clicked, where its menu opens
    pub(in crate::app) anchor: Option<Position>,
}

/// A link looked up in a folder: where, what, and where its menu opens.
#[derive(Debug, Clone)]
pub(super) struct Ask {
    /// The folder here it is looked up in
    pub(super) root: PathBuf,
    /// The link's path and line
    pub(super) target: FileTarget,
    /// The cell clicked, when the click had one
    pub(super) anchor: Option<Position>,
}

/// A link waiting for the list of its folder's files.
#[derive(Debug)]
struct Wait {
    ask: Ask,
    seek: Seek,
}

/// What a link waiting for the list of files looks for in it.
#[derive(Debug)]
pub(super) enum Seek {
    /// A file's path, as its segments, matched against the list's
    File(Vec<String>),
    /// What the workspace holds of a GitHub repo's `owner/repo`
    /// (`super::repo`)
    Repo,
}

/// The files a menu offers for a link, relative to the folder.
#[derive(Debug)]
struct Choices {
    root: PathBuf,
    paths: Vec<String>,
    line: Option<usize>,
}

impl App {
    /// The folder here a file link's path is looked up in: the workspace
    /// of the agent on screen, or, for a cloud agent, its project's
    /// folder on this computer, a checkout of what its machine holds.
    /// `None` without either.
    pub(super) fn link_search_root(&self) -> Option<PathBuf> {
        if !self.sandbox.is_remote() {
            return self.sandbox.root().map(Path::to_path_buf);
        }
        let project = self.project_of_agent(&self.active_agent_id)?;
        let summary = (self.project_list.every().iter()).find(|summary| summary.id == project)?;
        Some(PathBuf::from(&summary.folder)).filter(|folder| folder.is_dir())
    }

    /// The last tier: the files whose paths end with `segments`, from the
    /// list of the folder's files, waited for when it is being made.
    pub(super) fn find_file(&mut self, ask: Ask, segments: Vec<String>) {
        match (self.pending.file_link.index).lookup(&ask.root, &segments) {
            Lookup::Ready(found) => self.settle_file_link(ask, Found::of(found)),
            Lookup::Waiting => self.wait_for_files(ask, Seek::File(segments)),
        }
    }

    /// Have the link `ask` wait for the list of files, to `seek` in it.
    pub(super) fn wait_for_files(&mut self, ask: Ask, seek: Seek) {
        self.pending.file_link.waiting = Some(Wait { ask, seek });
    }

    /// Do what `found` says of the link `ask` looked up: open the one
    /// file, offer the several, or open the path as written, which says
    /// there is no such file (or asks a machine for it).
    pub(super) fn settle_file_link(&mut self, ask: Ask, found: Found) {
        let line = ask.target.line;
        match found {
            Found::One(path) => self.open_resolved(&path, line),
            Found::Several(paths) => self.offer_file_choices(ask, paths),
            Found::Nothing => self.open_resolved(&ask.target.path, line),
        }
    }

    /// Take the list of files once it is made, and finish the link
    /// waiting on it, unless the agent it was clicked for has gone.
    pub(in crate::app) fn poll_file_lookup(&mut self) {
        let links = &mut self.pending.file_link;
        links.index.poll();
        if links.index.is_building() {
            return;
        }
        let Some(wait) = links.waiting.take() else {
            return;
        };
        self.ticks.redraw = true;
        if self.link_search_root().as_ref() != Some(&wait.ask.root) {
            return;
        }
        match wait.seek {
            Seek::File(segments) => self.find_file(wait.ask, segments),
            Seek::Repo => self.find_repo(wait.ask),
        }
    }

    /// Whether a clicked link waits for the list of files.
    #[must_use]
    pub(crate) fn finding_file(&self) -> bool {
        self.pending.file_link.waiting.is_some()
    }

    /// Forget a link waiting for the list of files, as another is clicked.
    pub(super) fn forget_file_wait(&mut self) {
        self.pending.file_link.waiting = None;
    }

    /// Offer `paths`, the files the link `ask` may mean, in a menu at the
    /// cell clicked, or the chat's first cell; the first
    /// [`MAX_CHOICES`], with a notice saying how many matched when more
    /// did.
    fn offer_file_choices(&mut self, ask: Ask, mut paths: Vec<String>) {
        let total = paths.len();
        if total > MAX_CHOICES {
            paths.truncate(MAX_CHOICES);
            self.notifications.show(Some((
                format!(
                    "{total} files match {}; the first {MAX_CHOICES} are listed",
                    ask.target.path
                ),
                NotificationType::Warning,
            )));
        }
        let at = (ask.anchor)
            .or_else(|| (self.areas.chat_text).map(|area| Position::new(area.x, area.y)))
            .unwrap_or_default();
        let dropdown = Dropdown::new(paths.clone(), None);
        self.pending.file_link.choices = Some(Choices {
            root: ask.root,
            paths,
            line: ask.target.line,
        });
        self.open_dropdown(
            DropdownKind::FileMatch,
            Rect::new(at.x, at.y, 1, 1),
            dropdown,
        );
    }

    /// Open file `index` of the menu of a link's files, unless the agent
    /// it was offered for has gone.
    pub(in crate::app) fn open_file_choice(&mut self, index: usize) {
        let Some(choices) = self.pending.file_link.choices.take() else {
            return;
        };
        if self.link_search_root().as_ref() != Some(&choices.root) {
            return;
        }
        if let Some(path) = choices.paths.get(index) {
            self.open_resolved(path, choices.line);
        }
    }

    /// Wait for the list of files a clicked link waits on, and finish it,
    /// for tests, which never sleep.
    #[cfg(test)]
    pub(crate) fn settle_file_lookup(&mut self) {
        self.pending.file_link.index.finish();
        self.poll_file_lookup();
    }
}
