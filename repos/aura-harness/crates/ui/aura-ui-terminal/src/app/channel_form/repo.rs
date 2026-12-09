//! The new-channel form's repo: the Repo chooser ("None", "Existing
//! repo", "New repo"), the Repo URL under it, and the
//! [`ChannelRepoSetup`] they send.

use super::{ChannelField, ChannelForm};
use crate::events::{parse_repo_url, ChannelRepoSetup, RepoUrlError};
use zui::kit::ModalField;

/// What the Repo chooser is on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum RepoPick {
    /// Leave the folder as it is
    #[default]
    None,
    /// Use an existing repo
    Existing,
    /// Start a new one
    Init,
}

impl RepoPick {
    /// The choices, in the order Right walks them.
    const ORDER: [Self; 3] = [Self::None, Self::Existing, Self::Init];

    /// What the chooser shows.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Existing => "Existing repo",
            Self::Init => "New repo",
        }
    }

    /// What it does, under the chooser.
    const fn detail(self) -> &'static str {
        match self {
            Self::None => "The folder is used as it is",
            Self::Existing => "Cloned into the folder, or the checkout there is used",
            Self::Init => "git init in the folder, on branch main",
        }
    }

    /// What an empty Repo URL stands for.
    const fn url_placeholder(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Existing => "owner/name or a git URL; empty uses the folder's",
            Self::Init => "origin to link, optional: owner/name or a git URL",
        }
    }

    /// The choice after this one, or the one before, wrapping.
    fn cycled(self, forward: bool) -> Self {
        let at = Self::ORDER
            .iter()
            .position(|pick| *pick == self)
            .unwrap_or_default();
        let len = Self::ORDER.len();
        let next = if forward {
            (at + 1) % len
        } else {
            (at + len - 1) % len
        };
        Self::ORDER.get(next).copied().unwrap_or_default()
    }
}

impl ChannelForm {
    /// What the Repo chooser is on.
    #[cfg(test)]
    pub(crate) const fn repo_pick(&self) -> RepoPick {
        self.repo
    }

    /// Whether the Repo URL takes the cursor and text: only once a repo
    /// is chosen.
    pub(super) fn repo_url_enabled(&self) -> bool {
        self.detected_checkout.is_none() && self.repo != RepoPick::None
    }

    /// Choose the repo choice after the chosen one, or the one before.
    pub(super) fn cycle_repo(&mut self, forward: bool) {
        if self.detected_checkout.is_none() {
            self.repo = self.repo.cycled(forward);
        }
    }

    /// The repo set-up to send; text left in the URL counts only while a
    /// repo is chosen.
    ///
    /// # Errors
    /// The URL is refused ([`parse_repo_url`]).
    pub(super) fn repo_setup(&self) -> Result<ChannelRepoSetup, RepoUrlError> {
        if self.detected_checkout.is_some() {
            return Ok(ChannelRepoSetup::Existing { url: None });
        }
        let url = || parse_repo_url(self.text(ChannelField::RepoUrl));
        Ok(match self.repo {
            RepoPick::None => ChannelRepoSetup::None,
            RepoPick::Existing => ChannelRepoSetup::Existing { url: url()? },
            RepoPick::Init => ChannelRepoSetup::Init { origin: url()? },
        })
    }

    /// The Repo chooser's row, with what the choice does under it.
    pub(super) fn repo_field(&self) -> ModalField {
        if let Some(root) = &self.detected_checkout {
            return ModalField::choice(ChannelField::Repo.label(), "Detected checkout")
                .detail(Some(root.display().to_string()))
                .disabled(true);
        }
        ModalField::choice(ChannelField::Repo.label(), self.repo.label())
            .detail(Some(self.repo.detail().to_string()))
    }

    /// The Repo URL's row: disabled while no repo is chosen, and saying
    /// why a typed URL is refused.
    pub(super) fn repo_url_field(&self) -> ModalField {
        let error = if self.repo_url_enabled() {
            self.repo_setup().err().map(|error| error.to_string())
        } else {
            None
        };
        ModalField::text(ChannelField::RepoUrl.label())
            .placeholder(self.repo.url_placeholder())
            .disabled(!self.repo_url_enabled())
            .error(error)
    }
}
