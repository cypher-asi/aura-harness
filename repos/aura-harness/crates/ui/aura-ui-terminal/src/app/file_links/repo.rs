//! GitHub repositories named in the chat, and where a click on one goes.
//!
//! The chat links three shapes (`renderer::markdown::repo_refs`), in
//! prose and in a code span alike:
//! - `owner/repo` goes to `aura-repo:owner/repo`, decided when clicked;
//! - `owner/repo#12` goes to `https://github.com/owner/repo/issues/12`,
//!   which GitHub sends on to the pull request when 12 is one, as its own
//!   autolinks do;
//! - `github.com/...` without its scheme, and a code span that is all a
//!   GitHub URL, go to that page over `https`. A URL written out in prose
//!   was a link already.
//!
//! An `owner/repo` reads as a relative path too, so a click asks the
//! workspace first, as a file link does, and only what it holds nothing
//! of goes to GitHub:
//! 1. With no folder to look in (no workspace, or a cloud agent with no
//!    checkout of its project here), GitHub.
//! 2. A file at the path as written, or under a project of `repos/`,
//!    opens as a file link's would.
//! 3. Else, from the list of the workspace's files (made on a thread of
//!    its own, `index`): files whose paths end with it open, or are
//!    offered in a menu; a folder whose path ends with it says it is a
//!    folder and opens nothing; a folder named as its owner (`scripts/`
//!    of `scripts/run-x`) makes it a path, which no file is, and says so.
//! 4. Else, `https://github.com/owner/repo`.
//!
//! Decisions:
//! - A slug's names are GitHub's: an owner of ASCII letters, digits and
//!   single inner hyphens, at most 39; a repo of letters, digits, `-` and
//!   `_`, at most 100. A name with a `.` is left to the file links, so
//!   `owner/name.ext` still opens a file; such a repo is linked by its
//!   URL.
//! - What links is decided by shape alone, so a frame never waits on the
//!   disk: two plain words (`and/or`, and so `facebook/react`) and a
//!   branch (`aura/x`, `feature/y`) never link.
//! - An `aura-repo:` link is checked again when followed, as a markdown
//!   link may carry any text after the scheme.

use super::choose::{Ask, Seek};
use super::index::Lookup;
use super::resolve::{folder_matches, quick, suffix_matches, Found};
use super::FileTarget;
use crate::app::{App, NotificationType};
use std::sync::Arc;

/// Where an `owner/repo`'s link goes, before the slug.
pub(crate) const REPO_LINK_SCHEME: &str = "aura-repo:";

/// Longest name of a GitHub user or organization.
const OWNER_MAX: usize = 39;

/// Longest name of a GitHub repository.
const REPO_MAX: usize = 100;

/// The link that opens the repo `slug` (`owner/repo`).
pub(crate) fn repo_link_url(slug: &str) -> Arc<str> {
    Arc::from(format!("{REPO_LINK_SCHEME}{slug}"))
}

/// The `owner/repo` an `aura-repo:` link opens, if `url` is one to a
/// slug GitHub may hold.
pub(crate) fn repo_link_target(url: &str) -> Option<&str> {
    url.strip_prefix(REPO_LINK_SCHEME)
        .filter(|slug| is_repo_slug(slug))
}

/// The page of the repo `slug` on GitHub.
pub(crate) fn github_url(slug: &str) -> String {
    format!("https://github.com/{slug}")
}

/// Whether `slug` is `owner/repo` with names GitHub allows (see the
/// module's docs).
pub(crate) fn is_repo_slug(slug: &str) -> bool {
    slug.split_once('/')
        .is_some_and(|(owner, repo)| is_repo_owner(owner) && is_repo_name(repo))
}

/// A GitHub user's or organization's name: letters, digits and single
/// hyphens, neither first nor last.
pub(crate) fn is_repo_owner(owner: &str) -> bool {
    (1..=OWNER_MAX).contains(&owner.len())
        && owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !owner.starts_with('-')
        && !owner.ends_with('-')
        && !owner.contains("--")
}

/// A repository's name, less the `.` the file links keep for themselves.
fn is_repo_name(name: &str) -> bool {
    (1..=REPO_MAX).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

impl App {
    /// Open the repo `slug` (`owner/repo`) on GitHub, unless the
    /// workspace holds it as a path (see the module's docs).
    pub(in crate::app) fn open_repo_link(&mut self, slug: &str) {
        self.forget_file_wait();
        let (Some(root), Some(checkout)) = (self.link_search_root(), self.on_screen_checkout())
        else {
            self.open_link(&github_url(slug));
            return;
        };
        let ask = Ask {
            root,
            looked: vec![checkout.label.clone()],
            checkout,
            target: FileTarget {
                path: slug.to_string(),
                line: None,
                owners: Vec::new(),
            },
            anchor: self.pending.file_link.anchor,
            screen: self.screen(),
        };
        match quick(&ask.root, slug) {
            Found::Nothing => self.find_repo(ask),
            found => self.settle_file_link(ask, found),
        }
    }

    /// What the list of the workspace's files holds of the repo `ask`
    /// names, waited for when it is being made.
    pub(super) fn find_repo(&mut self, ask: Ask) {
        let segments: Vec<String> = ask.target.path.split('/').map(str::to_string).collect();
        let owner = segments.get(..1).unwrap_or_default();
        let found = (self.pending.file_link.index).search(&ask.root, |files| {
            let mut places = suffix_matches(files, &segments);
            places.extend(folder_matches(files, &segments));
            places.extend(folder_matches(files, owner));
            places
        });
        match found {
            Lookup::Ready(places) => self.settle_repo_link(ask, &places),
            Lookup::Waiting => self.wait_for_files(ask, Seek::Repo),
        }
    }

    /// Do what `places`, the files and folders of the workspace the repo
    /// `ask` names may mean, say: open its files, say it is a folder or
    /// no file, or open it on GitHub when there are none.
    fn settle_repo_link(&mut self, ask: Ask, places: &[String]) {
        let slug = ask.target.path.clone();
        let (files, folders): (Vec<&String>, Vec<&String>) = places
            .iter()
            .filter(|place| ask.root.join(place).exists())
            .partition(|place| ask.root.join(place).is_file());
        let tail = format!("/{slug}");
        if !files.is_empty() {
            let files = files.into_iter().cloned().collect();
            self.settle_file_link(ask, Found::of(files));
        } else if (folders.iter()).any(|folder| **folder == slug || folder.ends_with(&tail)) {
            self.notifications.show(Some((
                format!("{slug} is a folder in this agent's workspace"),
                NotificationType::Warning,
            )));
        } else if !folders.is_empty() {
            self.open_as_written(&ask);
        } else {
            self.open_link(&github_url(&slug));
        }
    }
}
