use super::*;

/// What [`update_channel`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ChannelUpdated {
    /// The channel's coordinator
    pub(crate) coordinator: AgentId,
    /// Whether the channel's project changed, moving its agents
    pub(crate) moved: bool,
    /// Whether its target branch changed
    pub(crate) retargeted: bool,
}

/// Why [`update_channel`] refused a project change: the coordinator is
/// running a turn, whose session works in the folder it had before.
#[derive(Debug, thiserror::Error)]
#[error("#{slug}'s coordinator is busy; change the project when it is idle")]
pub(crate) struct CoordinatorBusy {
    slug: String,
}

/// A channel's slug, title, description, project and placement, as the
/// edit form sends them: every one, each time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ChannelEdit {
    /// New slug; a blank one keeps the old slug. Another channel's slug,
    /// now or before a rename, is refused ([`SlugRefused`])
    pub(crate) slug: String,
    /// New title; a blank one keeps the old title
    pub(crate) title: String,
    /// New description
    pub(crate) description: String,
    /// Project its agents work in (`None`, or blank: no project)
    pub(crate) project_id: Option<String>,
    /// Selected directory within the project (`None`: its root)
    pub(crate) working_folder: Option<PathBuf>,
    /// Where the members it starts from now on run; members it has stay
    /// where they are
    pub(crate) placement: ChannelPlacement,
    /// The branch its merge queue lands on (`None`, or blank: detect it)
    pub(crate) target_branch: Option<String>,
}

/// Give channel `channel_id` the slug, title, description, project and
/// placement of `edit`.
///
/// A new slug is checked and written with the rest of the edit under
/// the channel store's write lock ([`ChannelStore::update_with`]), so it
/// can't race another rename or a new channel taking it. The old slug
/// keeps leading to the channel, and the channel's folder keeps its
/// first slug's name ([`ChannelRecord::slug_at_creation`]).
///
/// When the project changes, the coordinator moves: into the new project
/// (working in its folder), or, without one, back to the launch project
/// working in `<data_dir>/channels/<slug>/`. Every other member goes to
/// the coordinator's new project and keeps working in its own folder
/// (see [`move_placements`]), and the Projects tree shows the members
/// under the project, or leaves them out without one. The channel record
/// and every moved agent's row are written in one batch.
///
/// The reads and writes run off the async runtime. From reading the
/// channel and its members to updating [`AgentHub::hidden_members`] they
/// hold the registry lock, so a project change and an agent joining
/// ([`join_parent_channel`]) never interleave.
///
/// # Errors
/// Returns [`SlugRefused`] for a slug that is malformed or another
/// channel's; an error if the channel is unknown or archived, the project
/// would change while the coordinator is running a turn
/// ([`CoordinatorBusy`]), the new project is unknown or removed, the
/// channel's folder cannot be made, or the channel or the agents cannot
/// be written. Nothing changes on error.
pub(crate) async fn update_channel(
    hub: &Arc<AgentHub>,
    channel_id: &str,
    edit: ChannelEdit,
) -> anyhow::Result<ChannelUpdated> {
    store_of(hub)?;
    let title = edit.title.trim();
    let slug = super::rename::checked_slug(&edit.slug)?;
    let update = ChannelUpdate {
        slug,
        title: (!title.is_empty()).then(|| title.to_string()),
        description: Some(edit.description.trim().to_string()),
        project_id: None,
        working_folder: Some(edit.working_folder),
        placement: Some(edit.placement),
        target_branch: Some(crate::event_loop::channel_target::checked(
            edit.target_branch,
        )?),
    };
    let project_id = trimmed_project(edit.project_id);
    let hub = Arc::clone(hub);
    let id = channel_id.to_string();
    tokio::task::spawn_blocking(move || apply_update(&hub, &id, update, project_id.as_deref()))
        .await
        .context("channel update task failed")?
}

/// The blocking part of [`update_channel`]: `update` with `project_id`.
fn apply_update(
    hub: &AgentHub,
    channel_id: &str,
    mut update: ChannelUpdate,
    project_id: Option<&str>,
) -> anyhow::Result<ChannelUpdated> {
    let store = store_of(hub)?;
    // A channel's coordinator and its first slug, which names its folder,
    // never change, so the busy check and the folder a cleared project
    // needs can come before the lock. Turns start from the event loop,
    // which waits for this update.
    let before = open_record(store, channel_id)?;
    let selected = checked_folder(
        &lock(&hub.registry),
        project_id,
        update.working_folder.as_ref().and_then(Option::as_deref),
    )?;
    update.working_folder = Some(selected.clone());
    if (before.project_id.as_deref() != project_id || before.working_folder != selected)
        && hub.is_running(before.coordinator)
    {
        return Err(CoordinatorBusy { slug: before.slug }.into());
    }
    let folder = match project_id {
        Some(_) => selected.clone(),
        None => Some(make_folder(hub, before.slug_at_creation())?),
    };

    let mut registry = lock(&hub.registry);
    let channel = open_record(store, channel_id)?;
    let unchanged = ChannelUpdated {
        coordinator: channel.coordinator,
        moved: false,
        retargeted: update.target_branch.as_ref() != Some(&channel.target_branch),
    };
    if channel.project_id.as_deref() == project_id && channel.working_folder == selected {
        write_unmoved(store, &channel, update)?;
        return Ok(unchanged);
    }
    let home = new_home(&registry, channel_id, project_id, folder)?;
    let members = store
        .members(&channel.id)
        .with_context(|| format!("reading the members of channel {channel_id}"))?;
    let placements = move_placements(&mut registry, channel.coordinator, &members, home)?;
    update.project_id = Some(project_id.map(str::to_string));
    let updated = write_moved(store, &mut registry, &channel.id, update, &placements)?;
    super::rename::log_rename(&channel, &updated);
    update_hidden(hub, &members, project_id.is_some());
    drop(registry);
    info!(
        channel_id = %channel.id,
        slug = %channel.slug,
        from = channel.project_id.as_deref().unwrap_or(""),
        project_id = project_id.unwrap_or(""),
        moved = placements.len(),
        "Changed the channel's project"
    );
    Ok(ChannelUpdated {
        moved: true,
        ..unchanged
    })
}

fn write_unmoved(
    store: &ChannelStore,
    channel: &ChannelRecord,
    update: ChannelUpdate,
) -> anyhow::Result<()> {
    let updated = store
        .update(&channel.id, update, chrono::Utc::now())
        .map_err(|error| super::rename::refused(store, error.into()))
        .with_context(|| format!("updating channel {}", channel.id))?;
    super::rename::log_rename(channel, &updated);
    Ok(())
}

/// Write `update` of channel `channel_id` and the rows of the agents
/// `placements` move in one batch, under the channel store's write lock.
fn write_moved(
    store: &ChannelStore,
    registry: &mut AgentRegistry,
    channel_id: &str,
    update: ChannelUpdate,
    placements: &[AgentPlacement],
) -> anyhow::Result<ChannelRecord> {
    registry.place_agents(placements, |agents, rows| {
        store
            .update_with(channel_id, update, chrono::Utc::now(), |batch| {
                stage_rows(agents, rows, batch)
            })
            .map_err(|error| super::rename::refused(store, error))
            .with_context(|| format!("moving channel {channel_id} to its new project"))
    })
}

/// Make the folder of the channel made as `slug`, for a channel without
/// a project.
fn make_folder(hub: &AgentHub, slug: &str) -> anyhow::Result<PathBuf> {
    let folder = channel_folder(lock(&hub.registry).data_dir(), slug);
    std::fs::create_dir_all(&folder)
        .with_context(|| format!("creating channel folder {}", folder.display()))?;
    Ok(folder)
}

/// Where the coordinator of `channel_id` works with `project_id`: in it,
/// or without one in `folder`.
fn new_home(
    registry: &AgentRegistry,
    channel_id: &str,
    project_id: Option<&str>,
    folder: Option<PathBuf>,
) -> anyhow::Result<CoordinatorHome> {
    Ok(match (project_id, folder) {
        (Some(project_id), folder) => {
            check_project(registry, project_id)?;
            CoordinatorHome::Project(project_id.to_string(), folder)
        }
        (None, Some(folder)) => CoordinatorHome::Folder(folder),
        // Unreachable: the folder is made whenever there is no project.
        (None, None) => bail!("channel {channel_id} has no folder to work in"),
    })
}

/// List the `members` in the Projects tree when the channel has a
/// project, else hide them.
fn update_hidden(hub: &AgentHub, members: &[MemberRecord], has_project: bool) {
    let mut hidden = lock(&hub.hidden_members);
    for member in members {
        if has_project {
            hidden.remove(&member.agent_id);
        } else {
            hidden.insert(member.agent_id);
        }
    }
}

/// Move channel `channel_id` to the Archive.
///
/// # Errors
/// Returns an error if the channel is unknown or cannot be written.
pub(crate) async fn archive_channel(hub: &AgentHub, channel_id: &str) -> anyhow::Result<()> {
    let store = store_of(hub)?;
    let id = channel_id.to_string();
    let channel = blocking(store, move |store| store.archive(&id, chrono::Utc::now()))
        .await
        .with_context(|| format!("archiving channel {channel_id}"))?;
    info!(channel_id = %channel.id, slug = %channel.slug, "Archived channel");
    Ok(())
}
