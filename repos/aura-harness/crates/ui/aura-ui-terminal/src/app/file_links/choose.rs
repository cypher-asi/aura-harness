//! A file link whose path means more than its plain reading: the lookup
//! waiting on the list of files ([`FileIndex`]), and the menu of the
//! files it may mean, from which the user picks one.
//!
//! Both remember who was on screen when the link was clicked ([`Screen`]):
//! the agent and the folder here its links are looked up in. Once that
//! changed (another agent came on screen) they open nothing, so a late
//! answer never opens a file over another agent's chat.

use super::checkouts::{Checkout, Place};
use super::hunt::Reading;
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
    /// A file a link asked a machine for
    pub(super) reading: Option<Reading>,
    /// The cell of the link just clicked, where its menu opens
    pub(in crate::app) anchor: Option<Position>,
}

/// Who was on screen when a link was clicked: the agent, and the folder
/// here its links are looked up in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Screen {
    agent: String,
    root: Option<PathBuf>,
}

/// A link looked up in one checkout's folder: where, what, where its menu
/// opens, and where it was looked for before.
#[derive(Debug, Clone)]
pub(super) struct Ask {
    /// The folder here it is looked up in
    pub(super) root: PathBuf,
    /// The checkout that folder is of, where what is found opens
    pub(super) checkout: Checkout,
    /// The link's path and line
    pub(super) target: FileTarget,
    /// The cell clicked, when the click had one
    pub(super) anchor: Option<Position>,
    /// Where it was looked for and not found, for the notice saying so
    pub(super) looked: Vec<String>,
    pub(super) screen: Screen,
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

/// The files a menu offers for a link, relative to its checkout.
#[derive(Debug)]
struct Choices {
    checkout: Checkout,
    paths: Vec<String>,
    line: Option<usize>,
    screen: Screen,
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

    /// Who is on screen now, for a late answer to check against.
    pub(super) fn screen(&self) -> Screen {
        Screen {
            agent: self.active_agent_id.clone(),
            root: self.link_search_root(),
        }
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
    /// file, offer the several, or say there is none where it looked.
    pub(super) fn settle_file_link(&mut self, ask: Ask, found: Found) {
        let line = ask.target.line;
        match found {
            Found::One(path) => {
                if !self.open_found(&ask.checkout, &path, line) {
                    self.say_no_file(&ask.target.path, &ask.looked);
                }
            }
            Found::Several(paths) => self.offer_file_choices(ask, paths),
            Found::Nothing => self.say_no_file(&ask.target.path, &ask.looked),
        }
    }

    /// The path of `ask` as written, which the folder here holds nothing
    /// of: asked of its checkout's machine, or said to be no file.
    pub(super) fn open_as_written(&mut self, ask: Ask) {
        if let Place::Machine { agent_id, .. } = &ask.checkout.place {
            let (agent_id, path) = (agent_id.clone(), ask.target.path.clone());
            let at = (agent_id.as_str(), path.as_str(), ask.target.line);
            if self.read_on_machine(&ask.checkout, at, None).is_none() {
                return;
            }
        }
        self.say_no_file(&ask.target.path, &ask.looked);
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
        if self.screen() != wait.ask.screen {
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

    /// Forget a link waiting for the list of files or a machine, as
    /// another is clicked.
    pub(super) fn forget_file_wait(&mut self) {
        self.pending.file_link.waiting = None;
        self.pending.file_link.reading = None;
    }

    /// Offer `paths`, the files the link `ask` may mean, in a menu at the
    /// cell clicked, or the chat's first cell; the first
    /// [`MAX_CHOICES`], with a notice saying how many matched when more
    /// did.
    pub(super) fn offer_file_choices(&mut self, ask: Ask, mut paths: Vec<String>) {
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
            checkout: ask.checkout,
            paths,
            line: ask.target.line,
            screen: ask.screen,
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
        if self.screen() != choices.screen {
            return;
        }
        if let Some(path) = choices.paths.get(index) {
            if !self.open_found(&choices.checkout, path, choices.line) {
                self.say_no_file(path, std::slice::from_ref(&choices.checkout.label));
            }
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
