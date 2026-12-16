use super::*;

/// Make the channel `new` with a fresh coordinator, and register the
/// coordinator. With a project, the coordinator works in it; without,
/// in `<data_dir>/channels/<slug>/`, made here.
///
/// # Errors
/// Returns an error if the slug is invalid or taken, the project is
/// unknown or removed, the hub has no channel store, the folder cannot be
/// made, or the channel or registry cannot be written. Nothing is added
/// to the registry on error.
pub(crate) async fn create_channel(
    hub: &AgentHub,
    new: NewChannel,
) -> anyhow::Result<ChannelRecord> {
    let mut new = trimmed(new);
    new.target_branch = crate::event_loop::channel_target::checked(new.target_branch)?;
    let slug = new.slug.clone();
    if !valid_slug(&slug) {
        bail!("invalid channel name `{slug}`: use 1-40 characters of a-z, 0-9 and -");
    }
    let Some(store) = hub.channels.clone() else {
        bail!("channels are not available without the agent database");
    };
    ensure_free_slug(&store, &slug).await?;
    let home = coordinator_home(hub, &mut new).await?;
    let made_folder = match &home {
        CoordinatorHome::Folder(folder) => Some(folder.clone()),
        CoordinatorHome::Project(..) => None,
    };
    let (draft, row) = {
        let mut registry = lock(&hub.registry);
        if let Some(project_id) = &new.project_id {
            check_project(&registry, project_id)
                .with_context(|| format!("creating channel #{slug}"))?;
        }
        let draft = registry.coordinator_draft(home);
        let row = registry.record_for(&draft);
        (draft, row)
    };
    let created = blocking(&store, move |store| {
        store.create(new, &row, chrono::Utc::now())
    })
    .await
    .with_context(|| format!("creating channel #{slug}"));
    let channel = match created {
        Ok(channel) => channel,
        Err(error) => {
            if let Some(folder) = made_folder {
                remove_empty_folder(folder).await;
            }
            return Err(error);
        }
    };
    let coordinator = register_coordinator(hub, draft, &channel);
    info!(
        channel_id = %channel.id,
        slug = %channel.slug,
        project_id = channel.project_id.as_deref().unwrap_or(""),
        coordinator = %coordinator.agent_id().to_hex(),
        "Created channel"
    );
    Ok(channel)
}

/// The folder of the project new channel `new` works in, once it is
/// clear the channel can be made: its slug is good and free and its
/// project is listed. Its repo is set up there before the channel is
/// made, so a repo is never cloned for a channel that is then refused.
///
/// # Errors
/// The slug is invalid or taken, the channel has no project (a repo
/// needs a folder), the project is unknown or removed, or the hub has no
/// channel store.
pub(crate) async fn repo_folder(hub: &AgentHub, new: &NewChannel) -> anyhow::Result<PathBuf> {
    let slug = new.slug.trim();
    if !valid_slug(slug) {
        bail!("invalid channel name `{slug}`: use 1-40 characters of a-z, 0-9 and -");
    }
    let Some(store) = hub.channels.clone() else {
        bail!("channels are not available without the agent database");
    };
    ensure_free_slug(&store, slug).await?;
    let Some(project_id) = trimmed_project(new.project_id.clone()) else {
        bail!("a repo needs the channel's folder: choose its project");
    };
    let registry = lock(&hub.registry);
    let root = check_project(&registry, &project_id)?;
    let selected = checked_folder(&registry, Some(&project_id), new.working_folder.as_deref())?;
    Ok(selected.unwrap_or_else(|| root.to_path_buf()))
}

/// Fail if a channel has `slug`, now or before a rename, saying which.
async fn ensure_free_slug(store: &ChannelStore, slug: &str) -> anyhow::Result<()> {
    let holder = blocking(store, {
        let slug = slug.to_string();
        move |store| store.by_slug(&slug)
    })
    .await
    .with_context(|| format!("checking whether #{slug} exists"))?;
    if let Some(holder) = holder {
        bail!("{}", super::rename::taken_reason(slug, &holder));
    }
    Ok(())
}

/// Where the coordinator of a new channel `slug` works: in `project_id`,
/// or, without one, in the channel's folder, made here.
async fn coordinator_home(hub: &AgentHub, new: &mut NewChannel) -> anyhow::Result<CoordinatorHome> {
    let project_id = new.project_id.as_deref();
    let slug = &new.slug;
    new.working_folder = checked_folder(
        &lock(&hub.registry),
        project_id,
        new.working_folder.as_deref(),
    )?;
    Ok(match project_id {
        Some(project_id) => {
            CoordinatorHome::Project(project_id.to_string(), new.working_folder.clone())
        }
        None => {
            let folder = channel_folder(lock(&hub.registry).data_dir(), slug);
            tokio::fs::create_dir_all(&folder)
                .await
                .with_context(|| format!("creating channel folder {}", folder.display()))?;
            CoordinatorHome::Folder(folder)
        }
    })
}

/// Register `draft`, the coordinator of the just created `channel`, and
/// add it to the hub's member sets.
fn register_coordinator(
    hub: &AgentHub,
    draft: RegisteredAgent,
    channel: &ChannelRecord,
) -> RegisteredAgent {
    let coordinator = {
        let mut registry = lock(&hub.registry);
        let coordinator = registry.adopt(draft);
        registry.mark_channel_members([channel.coordinator]);
        coordinator
    };
    lock(&hub.channel_members).insert(channel.coordinator);
    if channel.project_id.is_none() {
        lock(&hub.hidden_members).insert(channel.coordinator);
    }
    // A cloud hub places it on a machine of its own before its first turn.
    hub.claim_for_cloud(channel.coordinator);
    coordinator
}

/// `new` with its fields trimmed, the title defaulting to the slug and a
/// blank project meaning none.
fn trimmed(new: NewChannel) -> NewChannel {
    let slug = new.slug.trim().to_string();
    let title = match new.title.trim() {
        "" => slug.clone(),
        title => title.to_string(),
    };
    NewChannel {
        title,
        description: new.description.trim().to_string(),
        slug,
        project_id: trimmed_project(new.project_id),
        working_folder: new.working_folder,
        placement: new.placement,
        target_branch: new.target_branch,
    }
}

/// Remove the folder a failed create made, if nothing was put in it.
async fn remove_empty_folder(folder: PathBuf) {
    if let Err(error) = tokio::fs::remove_dir(&folder).await {
        warn!(
            folder = %folder.display(),
            %error,
            "Could not remove the folder of a channel that was not created"
        );
    }
}
