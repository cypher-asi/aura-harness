//! Channels on the event loop: making a channel together with its
//! coordinator, starting the agents it hands work to, the project they
//! work in, the `<channel>` block of the coordinator's and its agents'
//! turns, the channels list the UI shows, the UI's channel actions, and
//! `/plan` in a channel's chat, which a new member plans.
//!
//! # Invariants
//!
//! * A channel and its coordinator's agent row land in one batch
//!   ([`ChannelStore::create`]); the coordinator joins the in-memory
//!   registry only after that batch landed, so a failed create leaves the
//!   registry as it was.
//! * The coordinator does no work itself. The agents it hands work to are
//!   top-level agents of the channel, not its subagents: [`add_agent`]
//!   writes a new one's agent row and member row in one batch, and
//!   registers it only once that landed. The agents they spawn join as
//!   subagents ([`join_parent_channel`]). At start-up, agents an older
//!   coordinator spawned under itself are made top-level
//!   ([`promote_members`]).
//! * The coordinator never enters plan mode. `/plan` in its chat, or a
//!   switch of it to plan mode, starts a new member that plans in its own
//!   chat instead ([`start_planner`]), then builds and ships the plan on
//!   its own, as any member's task.
//! * A channel with a project has its coordinator in that project, working
//!   in the selected directory or the project root. The coordinator and every agent
//!   under it are listed in the Projects tree. A channel without one has
//!   its coordinator in the launch project working in
//!   `<data_dir>/channels/<slug>/`, named after the slug the channel was
//!   made with, which a rename leaves ([`rename`]), and its members are
//!   left out of the Projects tree ([`AgentHub::hidden_members`]). A
//!   channel naming a project the registry doesn't list (unknown or
//!   removed) is treated as having none.
//! * Every member is in its coordinator's project. Every member but the
//!   coordinator has a folder of its own, pinned when it joins (or when
//!   the channel's project changes), so moving the coordinator never
//!   moves the work of agents spawned before.
//! * A project change writes the channel record and every moved agent's
//!   row in one batch, under the registry lock, and the registry changes
//!   in memory only once it landed ([`AgentRegistry::place_agents`]).
//!   Joins and project changes read the channel under the registry lock,
//!   so they serialize.
//! * A rename checks and writes the new slug with the rest of the edit
//!   under the channel store's write lock, so it can't race another
//!   rename or a create. The old slug keeps leading to the channel for
//!   what can't follow it ([`rename`]); a refused slug changes nothing
//!   and comes back to the edit form ([`SlugRefused`]).
//! * The registry lock is never held across an `await`; the channel
//!   store is read and written off the async runtime, but for the short
//!   synchronous joins and prompt reads documented on their functions.

use super::subagents::{lock, AgentHub};
use super::LoopState;
use crate::agent_definitions::COORDINATOR_DEFINITION;
use crate::agent_registry::{AgentPlacement, AgentRegistry, CoordinatorHome, RegisteredAgent};
use anyhow::{bail, Context};
use aura_core_types::AgentId;
use aura_store_db::agents::derive_agent_id;
use aura_store_db::{
    valid_slug, ChannelPlacement, ChannelRecord, ChannelStore, ChannelUpdate, MemberRecord,
    MemberRole, NewChannel, RegistryDiff, WriteBatch,
};
use aura_ui::events::{nest_members, AgentSummary, ChannelProjectView, ChannelSummary};
use aura_ui::host::PlacementView;
use aura_ui::UiCommand;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::{info, warn};

mod chat;
mod create;
mod git_files;
mod handlers;
mod join;
mod leads;
mod list;
mod load;
pub(in crate::event_loop) mod local;
mod member_stages;
mod member_tasks;
mod model_context;
mod moves;
mod open_todos;
mod plan;
mod project_repos;
mod prompt;
mod prompt_rules;
mod rename;
pub(super) use repo_setup::checkout_top;
mod repo_setup;
pub(crate) mod summaries;
pub(crate) mod surface;
mod update;
mod workspaces;

pub(crate) use chat::{
    drop_unanswered, drop_unanswered_from, is_relayed, post_from_member, post_note,
    post_plan_request, post_replies, post_replies_from, route_user_message, send_posts_of,
    take_digest, ChannelChat,
};
pub(crate) use create::{create_channel, repo_folder};
pub(super) use handlers::{
    handle_archive, handle_close, handle_create, handle_open, handle_repo_set_up, handle_update,
};
#[cfg(test)]
pub(crate) use join::join_parent_channel;
pub(crate) use join::{add_agent, add_agent_placed, join_or_warn};
pub(crate) use leads::{is_lead, is_lead_agent, runs_members, runs_members_agent, Teams};
use list::project_view;
#[cfg(test)]
use list::MISSING_PROJECT;
pub(crate) use list::{
    channel_in_project, channel_summaries, member_ids, open_channel_record, send_channels,
    send_channels_with,
};
#[cfg(test)]
use load::load_members;
pub(crate) use load::{load_channels, ChannelSets};
use load::{move_placements, stage_rows};
pub(crate) use model_context::{join_preamble, prepare_model_context};
pub(super) use moves::handle_move;
#[cfg(test)]
pub(super) use moves::{STOP_MESSAGE_FIRST, STOP_TODO_FIRST};
pub(crate) use open_todos::{members_on_todos, open_todos_block};
pub(crate) use plan::{is_coordinator_agent, plan_in_channel, start_planner};
#[cfg(test)]
pub(crate) use plan::{PLANNER_DEFINITION, PLANNER_WAITS, PLANS_HERE};
pub(crate) use project_repos::fill as fill_project_repos;
pub(in crate::event_loop) use project_repos::{handle_repository_refresh, RepositoryEdit};
pub(crate) use prompt::{
    channel_prompt, code_or_name, is_channel_agent, is_coordinator, members_now, state_word,
};
pub(crate) use rename::SlugRefused;
pub(crate) use repo_setup::{RepoSetups, SetUpDone};
pub(crate) use update::{archive_channel, update_channel, ChannelEdit, CoordinatorBusy};

/// The channel placement the UI's `placement` stands for.
pub(crate) const fn channel_placement(placement: PlacementView) -> ChannelPlacement {
    match placement {
        PlacementView::Local => ChannelPlacement::Local,
        PlacementView::Cloud => ChannelPlacement::Cloud,
    }
}

/// How the UI shows channel placement `placement`.
const fn placement_view(placement: ChannelPlacement) -> PlacementView {
    match placement {
        ChannelPlacement::Local => PlacementView::Local,
        ChannelPlacement::Cloud => PlacementView::Cloud,
    }
}

/// Directory under the data directory holding each channel's folder.
const CHANNELS_DIR: &str = "channels";

/// The folder a channel without a project works in.
fn channel_folder(data_dir: &Path, slug: &str) -> PathBuf {
    data_dir.join(CHANNELS_DIR).join(slug)
}

/// Whether `project_id` names a listed (registered, not removed) project
/// of `registry`.
pub(crate) fn is_known_project(registry: &AgentRegistry, project_id: &str) -> bool {
    registry.project(project_id).is_some_and(|p| !p.removed)
}

/// Whether `channel` has a project its agents can work in: one it names
/// that `registry` lists. A channel naming an unknown or removed project
/// is treated as having none: its members are hidden.
fn has_known_project(registry: &AgentRegistry, channel: &ChannelRecord) -> bool {
    channel
        .project_id
        .as_deref()
        .is_some_and(|project_id| is_known_project(registry, project_id))
}

/// Fail unless `project_id` names a listed project of `registry`.
fn check_project<'a>(registry: &'a AgentRegistry, project_id: &str) -> anyhow::Result<&'a Path> {
    match registry.project(project_id) {
        Some(project) if !project.removed => Ok(&project.folder),
        Some(project) => bail!("project {} was removed", project.name()),
        None => bail!("there is no project {project_id}"),
    }
}

/// Resolve an explicit channel directory against its project. Canonicalizing
/// both paths also rejects escapes through symlinks or `..`.
fn checked_folder(
    registry: &AgentRegistry,
    project_id: Option<&str>,
    selected: Option<&Path>,
) -> anyhow::Result<Option<PathBuf>> {
    let Some(selected) = selected else {
        return Ok(None);
    };
    let id = project_id.context("a working folder needs a project")?;
    let project = check_project(registry, id)?;
    let root = project
        .canonicalize()
        .with_context(|| format!("opening project folder {}", project.display()))?;
    let folder = root
        .join(selected)
        .canonicalize()
        .with_context(|| format!("opening working folder {}", selected.display()))?;
    if !folder.starts_with(&root) || !folder.is_dir() {
        bail!(
            "working folder {} must be a directory within {}",
            selected.display(),
            root.display()
        );
    }
    Ok((folder != root).then_some(folder))
}

/// `project_id` trimmed, `None` when blank.
fn trimmed_project(project_id: Option<String>) -> Option<String> {
    project_id
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
}

/// Run `read` on a clone of `store` off the async runtime.
async fn blocking<T: Send + 'static>(
    store: &ChannelStore,
    read: impl FnOnce(&ChannelStore) -> Result<T, aura_store_db::ChannelError> + Send + 'static,
) -> anyhow::Result<T> {
    let store = store.clone();
    let result = tokio::task::spawn_blocking(move || read(&store))
        .await
        .context("channel store task failed")?;
    Ok(result?)
}

/// The channel store, or why channels are unavailable.
fn store_of(hub: &AgentHub) -> anyhow::Result<&ChannelStore> {
    hub.channels
        .as_ref()
        .context("channels are not available without the agent database")
}

/// The channel `channel_id`, unless it is missing or archived; read
/// synchronously.
fn open_record(store: &ChannelStore, channel_id: &str) -> anyhow::Result<ChannelRecord> {
    let channel = store
        .get(channel_id)
        .with_context(|| format!("reading channel {channel_id}"))?;
    match channel {
        Some(channel) if !channel.archived => Ok(channel),
        Some(channel) => bail!("#{} is archived", channel.slug),
        None => bail!("there is no channel {channel_id}"),
    }
}

#[cfg(test)]
mod tests;
