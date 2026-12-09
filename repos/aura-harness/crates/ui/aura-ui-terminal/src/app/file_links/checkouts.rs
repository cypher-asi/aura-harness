//! The checkouts a file link is looked for in, best first: its owners'
//! (see `owners`), then the agent on screen's, then the project's folder
//! on this computer, the user's own checkout. Each is a folder here, or
//! an agent's cloud machine, which is asked for the file.
//!
//! A local member works in a git worktree of its own, whose folder its
//! channel's member list gives (`AgentSummary::workspace`). A cloud
//! member works in a clone on its machine; its project's folder here, a
//! checkout of the same repository, is where a short path is looked up
//! before the machine is asked for it.

use crate::app::App;
use crate::host::PlacementView;
use std::path::{Path, PathBuf};

/// A checkout a file link may be in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Checkout {
    /// What a notice calls it: `RUS765's checkout`
    pub(super) label: String,
    pub(super) place: Place,
    /// Whether it is the agent on screen's, whose files show untitled
    pub(super) on_screen: bool,
}

/// Where a checkout is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Place {
    /// A folder on this computer
    Here(PathBuf),
    /// An agent's cloud machine, and its project's folder here when there
    /// is one
    Machine {
        agent_id: String,
        here: Option<PathBuf>,
    },
}

impl Checkout {
    /// The folder here whose files a path is looked up in.
    pub(super) fn folder(&self) -> Option<&Path> {
        match &self.place {
            Place::Here(root) => Some(root),
            Place::Machine { here, .. } => here.as_deref(),
        }
    }
}

/// What a notice calls the agent on screen's checkout.
pub(super) const ON_SCREEN: &str = "this agent's workspace";
/// What a notice calls the agent on screen's cloud machine.
const ON_SCREEN_MACHINE: &str = "this agent's cloud machine";
/// What a notice calls the project's folder on this computer.
const PROJECT_FOLDER: &str = "the project folder";

impl App {
    /// Where a link owned by `owners` (ids or codes, best first) is looked
    /// for, best first, each place once.
    pub(super) fn link_checkouts(&self, owners: &[String]) -> Vec<Checkout> {
        let mut checkouts: Vec<Checkout> = Vec::new();
        let found = owners
            .iter()
            .filter_map(|owner| self.owner_checkout(owner))
            .chain(self.on_screen_checkout())
            .chain(self.project_checkout());
        for checkout in found {
            if !checkouts.iter().any(|kept| kept.place == checkout.place) {
                checkouts.push(checkout);
            }
        }
        checkouts
    }

    /// The checkout of the agent on screen: its workspace here, or its
    /// cloud machine with its project's folder here.
    pub(super) fn on_screen_checkout(&self) -> Option<Checkout> {
        let place = if self.sandbox.is_remote() {
            Place::Machine {
                agent_id: self.active_agent_id.clone(),
                here: self.link_search_root(),
            }
        } else {
            Place::Here(self.sandbox.root()?.to_path_buf())
        };
        let label = match place {
            Place::Here(_) => ON_SCREEN,
            Place::Machine { .. } => ON_SCREEN_MACHINE,
        };
        Some(Checkout {
            label: label.to_string(),
            place,
            on_screen: true,
        })
    }

    /// The folder here of the project of the agent on screen: the user's
    /// own checkout.
    fn project_checkout(&self) -> Option<Checkout> {
        let folder = self.project_folder_of(&self.active_agent_id)?;
        Some(Checkout {
            label: PROJECT_FOLDER.to_string(),
            place: Place::Here(folder),
            on_screen: false,
        })
    }

    /// The folder here of `agent_id`'s project, when it is on disk.
    fn project_folder_of(&self, agent_id: &str) -> Option<PathBuf> {
        let project = self.project_of_agent(agent_id)?;
        let summary = (self.project_list.every().iter()).find(|summary| summary.id == project)?;
        Some(PathBuf::from(&summary.folder)).filter(|folder| folder.is_dir())
    }

    /// The checkout of the agent `owner` (an id or a code) names: the
    /// agent on screen's, a cloud agent's machine, or a local agent's
    /// folder. `None` for an agent the app doesn't know, or a local one
    /// whose folder it doesn't.
    fn owner_checkout(&self, owner: &str) -> Option<Checkout> {
        let id = match self.known_agent(owner) {
            Some(agent) => agent.id.clone(),
            None => self.agent_link_target(owner)?,
        };
        if id == self.active_agent_id {
            return self.on_screen_checkout();
        }
        let agent = self.known_agent(&id)?;
        let name = agent.code.clone().unwrap_or_else(|| agent.name.clone());
        let folder = self.agent_folder(&id);
        let cloud = self
            .placement_state_of(&id)
            .map_or(agent.cloud_machine, |state| {
                state.placement == PlacementView::Cloud
            });
        if cloud {
            let here = folder
                .filter(|folder| folder.is_dir())
                .or_else(|| self.project_folder_of(&id));
            return Some(Checkout {
                label: format!("{name}'s cloud machine"),
                place: Place::Machine {
                    agent_id: id,
                    here,
                },
                on_screen: false,
            });
        }
        Some(Checkout {
            label: format!("{name}'s checkout"),
            place: Place::Here(folder?),
            on_screen: false,
        })
    }

    /// The folder `agent_id` works in, as the channels' member lists give
    /// it: a local member's worktree, a cloud member's project folder.
    fn agent_folder(&self, agent_id: &str) -> Option<PathBuf> {
        (self.channels().iter())
            .flat_map(|channel| channel.members.iter().chain(&channel.archived_members))
            .filter(|member| member.id == agent_id)
            .find_map(|member| member.workspace.as_ref()?.folder.as_deref())
            .filter(|folder| !folder.trim().is_empty())
            .map(PathBuf::from)
    }
}
