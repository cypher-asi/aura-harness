//! File paths in the chat's text as links: where one goes, and opening
//! the file of one clicked.
//!
//! The chat makes a link of a path an agent wrote in prose that names a
//! file (`renderer::markdown::identifiers::file_path`), going to
//! `aura-file:<path>`, or `aura-file:<path>:<line>` when a line followed
//! it. Such a link never reaches the system's opener: a click opens the
//! file over the chat ([`App::open_file_link`]), as a `read_file` step
//! does, and a plan as a plan document.
//!
//! Agents often write a path short: from a project of the monorepo's
//! `repos/`, or from a crate's folder. So a path is looked up in tiers,
//! and the first that finds any file decides (`resolve`):
//! 1. the path as written, from the workspace's root;
//! 2. the path under each project folder of `repos/`;
//! 3. a file whose path ends with it, on whole segments, from the list
//!    of the workspace's files made on a thread of its own (`index`).
//!
//! One file found opens; several open a menu of them to pick from
//! (`choose`); none says so. A path that is absolute or has a `..` only
//! ever means itself. A cloud agent's link is looked up in its project's
//! folder on this computer, and what it finds is asked of the machine;
//! with no such folder, or nothing found there, the machine is asked for
//! the path as written.
//!
//! A GitHub repo's `owner/repo` is a path's shape too: its link
//! (`aura-repo:`) is looked up in the same tiers and opens the repo on
//! GitHub only when the workspace holds nothing of it (`repo`).
//!
//! Invariants:
//! - A path opens only inside the workspace of the agent on screen
//!   (`sandbox.root()`): a relative one is read from there, and one that
//!   leaves it, by `..` or, on this computer, through a symlink, opens
//!   nothing and says so. So does a file that is not there. A file a
//!   lookup finds is opened through the same check.
//! - The chat checks no file while it draws: whether a path is a link is
//!   its shape alone, so a frame never waits on the disk or a machine.
//! - A click never walks the workspace on the UI thread: the first two
//!   tiers ask the disk a few times, the third waits for its list.

mod choose;
mod index;
mod repo;
mod resolve;

use super::plan_doc::is_plan_file;
use super::{App, DetailView, FileView, NotificationType};
use choose::Ask;
pub(crate) use choose::FileLinkState;
pub(crate) use repo::{github_url, is_repo_owner, is_repo_slug, repo_link_target, repo_link_url};
use resolve::{link_segments, quick, Found};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// Where a file path's link goes, before the path.
pub(crate) const FILE_LINK_SCHEME: &str = "aura-file:";

/// The link that opens `path`, at 1-based `line` when given.
pub(crate) fn file_link_url(path: &str, line: Option<usize>) -> Arc<str> {
    match line {
        Some(line) => Arc::from(format!("{FILE_LINK_SCHEME}{path}:{line}")),
        None => Arc::from(format!("{FILE_LINK_SCHEME}{path}")),
    }
}

/// A file a link opens, the 1-based line it opens at, and whose checkouts
/// it is looked for in first (see `owners`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileTarget {
    pub(crate) path: String,
    pub(crate) line: Option<usize>,
    /// Agents' ids or codes, best first
    pub(crate) owners: Vec<String>,
}

/// The link that opens `path` in the checkout of the agents `owners`
/// names first (ids or codes), at 1-based `line` when given.
pub(crate) fn owned_file_link_url(path: &str, line: Option<usize>, owners: &[String]) -> Arc<str> {
    FileTarget {
        path: path.to_string(),
        line,
        owners: owners.to_vec(),
    }
    .url()
}

/// The file an `aura-file:` link opens, if `url` is one.
pub(crate) fn file_link_target(url: &str) -> Option<FileTarget> {
    let rest = url.strip_prefix(FILE_LINK_SCHEME)?;
    let (rest, owners) = match rest.split_once(owners::OWNERS_MARK) {
        Some((rest, owners)) => (rest, owners::parse_owners(owners)),
        None => (rest, Vec::new()),
    };
    let numbered = rest
        .rsplit_once(':')
        .and_then(|(path, line)| Some((path, line.parse::<usize>().ok()?)));
    let (path, line) = match numbered {
        Some((path, line)) => (path, Some(line)),
        None => (rest, None),
    };
    (!path.is_empty()).then(|| FileTarget {
        path: path.to_string(),
        line,
        owners,
    })
}

/// The text a copy of the chat link to `url` puts on the clipboard: the
/// path a file's link opens, as written, a repo's page on GitHub, else
/// `url` itself.
#[must_use]
pub fn link_copy_text(url: &str) -> String {
    if let Some(slug) = repo_link_target(url) {
        return github_url(slug);
    }
    file_link_target(url).map_or_else(|| url.to_string(), |target| target.path)
}

impl App {
    /// Open the file `target` names over the chat, looked up in tiers
    /// (see the module's docs): one file found opens, several are offered
    /// in a menu, none opens nothing and shows a notice saying so.
    pub(in crate::app) fn open_file_link(&mut self, target: &FileTarget) {
        self.forget_file_wait();
        let Some(root) = self.link_search_root() else {
            self.open_resolved(&target.path, target.line);
            return;
        };
        let ask = Ask {
            root,
            target: target.clone(),
            anchor: self.pending.file_link.anchor,
        };
        match quick(&ask.root, &target.path) {
            Found::Nothing => match link_segments(&target.path) {
                Some(segments) => self.find_file(ask, segments),
                None => self.settle_file_link(ask, Found::Nothing),
            },
            found => self.settle_file_link(ask, found),
        }
    }

    /// Open `path`, relative to the workspace of the agent on screen, at
    /// 1-based `line` when given: a plan as a plan document, any other
    /// file in the file view at its line. Read here, or asked of the
    /// machine when the agent on screen works on one. A path outside the
    /// agent's workspace, or no file, opens nothing and shows a notice
    /// saying so.
    fn open_resolved(&mut self, path: &str, line: Option<usize>) {
        let Some(file) = self.workspace_file(path) else {
            self.notifications.show(Some((
                format!("No file {path} in this agent's workspace"),
                NotificationType::Warning,
            )));
            return;
        };
        let line = line.map(|line| line.saturating_sub(1));
        if is_plan_file(&file) {
            self.open_plan_doc(&file, None);
        } else if self.sandbox.is_remote() {
            self.ask_remote_file(&file, None, line);
        } else {
            let mut view = FileView::load(&file, self.sandbox.root());
            if let Some(line) = line {
                view.jump_to(line);
            }
            self.open_detail(DetailView::File(Box::new(view)));
        }
    }

    /// `path` read from the workspace of the agent on screen, when it is
    /// inside it: on this computer a file there, resolved through any
    /// symlink; on a machine, a path that no `..` takes out of it.
    pub(in crate::app) fn workspace_file(&self, path: &str) -> Option<PathBuf> {
        let root = self.sandbox.root()?;
        let full = root.join(path);
        if self.sandbox.is_remote() {
            let folded = fold_dots(&full)?;
            return folded.starts_with(fold_dots(root)?).then_some(folded);
        }
        let (file, root) = (full.canonicalize().ok()?, root.canonicalize().ok()?);
        (file.starts_with(&root) && file.is_file()).then_some(full)
    }
}

/// `path` with its `.` and `..` folded away as written, without asking
/// the disk; `None` when a `..` climbs past its start.
fn fold_dots(path: &Path) -> Option<PathBuf> {
    let mut folded = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !folded.pop() {
                    return None;
                }
            }
            other => folded.push(other),
        }
    }
    Some(folded)
}
