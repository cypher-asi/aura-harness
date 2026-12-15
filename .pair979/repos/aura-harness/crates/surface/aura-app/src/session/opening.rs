//! Which agent a session opens on: the chat the UI was in when it last
//! closed, so the first chat the user sees is the one they left and it
//! is never loaded twice.

use crate::agent_registry::{AgentRegistry, RegisteredAgent};
use crate::isolation::member::absolute_in;
use aura_core_types::AgentId;
use aura_store_db::{ChannelStore, RocksStore};
use std::path::PathBuf;
use tracing::{debug, warn};

/// The chat a session opens on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenOn {
    /// A channel, by id: its coordinator's chat
    Channel(String),
    /// An agent, by hex id
    Agent(String),
}

impl OpenOn {
    /// What a UI's saved selection opens on: the channel it had open when
    /// channels were in front, else the agent it was last on, if any.
    #[must_use]
    pub fn from_last(
        channels_in_front: bool,
        channel: Option<&str>,
        agent: Option<&str>,
    ) -> Option<Self> {
        match (channels_in_front, channel, agent) {
            (true, Some(channel), _) => Some(Self::Channel(channel.to_string())),
            (_, _, Some(agent)) => Some(Self::Agent(agent.to_string())),
            _ => None,
        }
    }
}

/// The data directory `options` name: `dir`, else `AURA_DATA_DIR`, else
/// `./aura_data`, made absolute against the working directory. A UI
/// reads what it saved there before the session starts.
///
/// Absolute because member worktrees are made under it by git run in
/// another folder (the repository's top): a relative path would put them
/// where the app never looks ([`crate::isolation::member`]).
#[must_use]
pub fn data_dir(options: &super::SessionOptions) -> PathBuf {
    let named = options
        .dir
        .clone()
        .or_else(|| std::env::var("AURA_DATA_DIR").ok().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("./aura_data"));
    // `absolute` fails only on an empty path or an unreadable working
    // directory; the path as named is the best there is then.
    std::path::absolute(&named).unwrap_or(named)
}

/// Anchor each agent's own folder that is stored relative (as builds
/// with a relative data directory stored member worktrees) to `root`, the
/// launch directory the app resolved it against, so worktree checks and
/// repairs see where it really is. A folder that can't be saved is
/// logged and left as it is.
pub(crate) fn anchor_relative_folders(registry: &mut AgentRegistry, root: &std::path::Path) {
    let relative: Vec<(AgentId, PathBuf)> = registry
        .agents()
        .iter()
        .filter_map(|agent| {
            let folder = agent
                .folder
                .as_ref()
                .filter(|folder| folder.is_relative())?;
            Some((agent.agent_id(), absolute_in(root, folder)))
        })
        .collect();
    for (agent, folder) in relative {
        if let Err(error) = registry.set_folder(agent, folder) {
            warn!(%agent, %error, "Could not anchor an agent's relative folder");
        }
    }
}

/// Where the user's appearance (day or night, panel borders) is kept:
/// in `AURA_HOME`, as it is the user's choice rather than a project's, so
/// the terminal and the desktop share it; in the data directory when
/// there is no home to resolve.
#[must_use]
pub fn appearance_file(options: &super::SessionOptions) -> PathBuf {
    let home = aura_config::AuraHome::resolve().map(|home| home.path);
    aura_ui::Appearance::file_in(&home.unwrap_or_else(|_| data_dir(options)))
}

/// The agent to open on: `open_on`'s, made the registry's active one,
/// when it is a listed agent (or a listed channel's coordinator); else
/// the registry's active agent.
pub(super) fn agent_to_open(
    registry: &mut AgentRegistry,
    store: &RocksStore,
    open_on: Option<&OpenOn>,
) -> RegisteredAgent {
    if let Some(agent) = open_on.and_then(|open_on| wanted(registry, store, open_on)) {
        if registry.active().agent_id() != agent {
            if let Err(error) = registry.set_active(agent) {
                warn!(%agent, %error, "Could not open on the chat the app was last in");
            }
        }
    }
    registry.active().clone()
}

/// The agent `open_on` names, when it is listed and not archived.
fn wanted(registry: &AgentRegistry, store: &RocksStore, open_on: &OpenOn) -> Option<AgentId> {
    let agent = match open_on {
        OpenOn::Agent(hex) => AgentId::from_hex(hex).ok()?,
        OpenOn::Channel(id) => match ChannelStore::for_store(store).get(id) {
            Ok(Some(channel)) if !channel.archived => channel.coordinator,
            Ok(_) => return None,
            Err(error) => {
                debug!(channel = %id, %error, "Could not read the channel the app was last in");
                return None;
            }
        },
    };
    registry
        .find(agent)
        .filter(|found| !found.archived)
        .map(RegisteredAgent::agent_id)
}

#[cfg(test)]
mod tests;
