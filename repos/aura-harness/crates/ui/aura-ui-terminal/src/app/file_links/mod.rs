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
//! Invariants:
//! - A path opens only inside the workspace of the agent on screen
//!   (`sandbox.root()`): a relative one is read from there, and one that
//!   leaves it, by `..` or, on this computer, through a symlink, opens
//!   nothing and says so. So does a file that is not there.
//! - The chat checks no file while it draws: whether a path is a link is
//!   its shape alone, so a frame never waits on the disk or a machine.

use super::plan_doc::is_plan_file;
use super::{App, DetailView, FileView, NotificationType};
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

/// A file a link opens, and the 1-based line it opens at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileTarget {
    pub(crate) path: String,
    pub(crate) line: Option<usize>,
}

/// The file an `aura-file:` link opens, if `url` is one.
pub(crate) fn file_link_target(url: &str) -> Option<FileTarget> {
    let rest = url.strip_prefix(FILE_LINK_SCHEME)?;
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
    })
}

/// The text a copy of the chat link to `url` puts on the clipboard: the
/// path a file's link opens, as written, else `url` itself.
#[must_use]
pub fn link_copy_text(url: &str) -> String {
    file_link_target(url).map_or_else(|| url.to_string(), |target| target.path)
}

impl App {
    /// Open the file `target` names over the chat: a plan as a plan
    /// document, any other file in the file view at its line. Read here,
    /// or asked of the machine when the agent on screen works on one. A
    /// path outside the agent's workspace, or no file, opens nothing and
    /// shows a notice saying so.
    pub(in crate::app) fn open_file_link(&mut self, target: &FileTarget) {
        let Some(file) = self.workspace_file(&target.path) else {
            self.notifications.show(Some((
                format!("No file {} in this agent's workspace", target.path),
                NotificationType::Warning,
            )));
            return;
        };
        let line = target.line.map(|line| line.saturating_sub(1));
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
