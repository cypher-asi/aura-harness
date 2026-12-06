//! The repo set-ups running off the event loop: which new channels'
//! repos are being set up, in which folders, and where each one's end
//! reaches the loop (see the module doc of `repo_setup`).
//!
//! # Invariants
//!
//! - At most one set-up runs per slug, and per folder tree: a folder
//!   that is, holds or is inside one being set up is refused, as two
//!   gits writing the same checkout would trip over each other.
//! - Every set-up [`RepoSetups::start`] runs sends exactly one
//!   [`SetUpDone`], whether git succeeded, failed or its task panicked,
//!   so the loop always frees its slug and folder ([`RepoSetups::end`]).

use super::{set_up, RepoOutcome};
use crate::event_loop::subagents::lock;
use aura_store_db::NewChannel;
use aura_ui::events::{ChannelRepoSetup, ChannelSetupView};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tokio::sync::mpsc;
use tracing::info;

/// A set-up that ended, back on the event loop.
#[derive(Debug)]
pub(crate) struct SetUpDone {
    /// The channel to make once its repo is set up
    pub(crate) new: NewChannel,
    /// The folder its repo was set up in
    pub(crate) folder: PathBuf,
    /// What the set-up did there, or why it failed
    pub(crate) outcome: anyhow::Result<RepoOutcome>,
}

/// Why a set-up doesn't start.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum SetupBusy {
    /// Another set-up is for a channel with this slug
    #[error("#{0}'s repo is being set up: wait for it to finish")]
    Slug(String),
    /// Another set-up writes in this folder, or one around or inside it
    #[error("{folder} is being set up as #{slug}'s repo: wait for it to finish")]
    Folder { folder: String, slug: String },
}

/// One set-up under way.
#[derive(Debug, Clone)]
struct Running {
    slug: String,
    folder: PathBuf,
}

/// The set-ups under way and where their ends go, for the event loop.
pub(crate) struct RepoSetups {
    tx: mpsc::UnboundedSender<SetUpDone>,
    taken: Mutex<Option<mpsc::UnboundedReceiver<SetUpDone>>>,
    /// Oldest first
    running: Mutex<Vec<Running>>,
}

impl Default for RepoSetups {
    fn default() -> Self {
        let (tx, taken) = mpsc::unbounded_channel();
        Self {
            tx,
            taken: Mutex::new(Some(taken)),
            running: Mutex::default(),
        }
    }
}

impl RepoSetups {
    /// The ends of the set-ups, for the event loop; `None` once taken.
    pub(crate) fn take(&self) -> Option<mpsc::UnboundedReceiver<SetUpDone>> {
        lock(&self.taken).take()
    }

    /// Refuse `slug` while a set-up runs for it.
    ///
    /// # Errors
    /// [`SetupBusy::Slug`] while it does.
    pub(crate) fn check_slug(&self, slug: &str) -> Result<(), SetupBusy> {
        let running = lock(&self.running);
        if running.iter().any(|setup| setup.slug == slug) {
            return Err(SetupBusy::Slug(slug.to_string()));
        }
        Ok(())
    }

    /// Note a set-up of `slug`'s repo in `folder`, unless one runs for
    /// the slug or the folder tree.
    ///
    /// # Errors
    /// [`SetupBusy`] says which set-up is in the way.
    pub(crate) fn begin(&self, slug: &str, folder: &Path) -> Result<(), SetupBusy> {
        let mut running = lock(&self.running);
        for setup in running.iter() {
            if setup.slug == slug {
                return Err(SetupBusy::Slug(slug.to_string()));
            }
            if setup.folder.starts_with(folder) || folder.starts_with(&setup.folder) {
                return Err(SetupBusy::Folder {
                    folder: setup.folder.display().to_string(),
                    slug: setup.slug.clone(),
                });
            }
        }
        running.push(Running {
            slug: slug.to_string(),
            folder: folder.to_path_buf(),
        });
        Ok(())
    }

    /// The set-up of `slug` ended: its slug and folder are free again.
    pub(crate) fn end(&self, slug: &str) {
        lock(&self.running).retain(|setup| setup.slug != slug);
    }

    /// The set-ups under way, oldest first, as the UI lists them.
    pub(crate) fn views(&self) -> Vec<ChannelSetupView> {
        (lock(&self.running).iter())
            .map(|setup| ChannelSetupView {
                slug: setup.slug.clone(),
                folder: setup.folder.display().to_string(),
            })
            .collect()
    }

    /// Set `folder`'s repo up as `repo` asks, for channel `new`, on a
    /// task of its own; its [`SetUpDone`] reaches the loop through
    /// [`Self::take`]'s receiver. Call [`Self::begin`] first.
    pub(crate) fn start(&self, new: NewChannel, folder: PathBuf, repo: ChannelRepoSetup) {
        let back = self.tx.clone();
        info!(slug = %new.slug, folder = %folder.display(), "Setting up a new channel's repo");
        tokio::spawn(async move {
            let job = tokio::spawn({
                let folder = folder.clone();
                async move { set_up(&folder, &repo).await }
            });
            // A set-up that panicked still ends, so its slug is freed.
            let outcome = job
                .await
                .unwrap_or_else(|error| Err(anyhow::anyhow!("the set-up stopped: {error}")));
            info!(slug = %new.slug, ok = outcome.is_ok(), "A new channel's repo set-up ended");
            // The loop is gone when this fails: nobody is left to tell.
            let _ = back.send(SetUpDone {
                new,
                folder,
                outcome,
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{RepoSetups, SetupBusy};
    use std::path::Path;

    #[test]
    fn a_slug_or_folder_tree_being_set_up_is_refused_until_it_ends() {
        let setups = RepoSetups::default();
        setups.begin("site", Path::new("/work/site")).unwrap();
        assert_eq!(
            setups.check_slug("site"),
            Err(SetupBusy::Slug("site".to_string()))
        );
        assert_eq!(setups.check_slug("docs"), Ok(()));
        assert_eq!(
            setups.begin("site", Path::new("/work/other")),
            Err(SetupBusy::Slug("site".to_string()))
        );
        for folder in ["/work/site", "/work/site/sub", "/work"] {
            assert!(
                matches!(
                    setups.begin("docs", Path::new(folder)),
                    Err(SetupBusy::Folder { slug, .. }) if slug == "site"
                ),
                "{folder}"
            );
        }
        // A sibling whose name only starts the same is another folder.
        setups.begin("blog", Path::new("/work/site-blog")).unwrap();
        let slugs: Vec<String> = setups.views().into_iter().map(|v| v.slug).collect();
        assert_eq!(slugs, ["site", "blog"]);

        setups.end("site");
        assert_eq!(setups.check_slug("site"), Ok(()));
        setups.begin("docs", Path::new("/work/site")).unwrap();
    }
}
