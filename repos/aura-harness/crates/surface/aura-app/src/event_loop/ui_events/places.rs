//! UI events for channels, where agents run, cloud machines' files,
//! integrations and workflows.

use crate::event_loop::{channels, cloud, factory, LoopState};
use aura_ui::events::ChannelProjectEvent;
use aura_ui::UiEvent;

/// Channels and cloud placement.
pub(super) async fn handle(state: &mut LoopState<'_>, event: UiEvent) {
    match event {
        UiEvent::SetPlacement {
            agent_id,
            placement,
        } => cloud::handle_set_placement(state, &agent_id, placement).await,
        UiEvent::HostAction { agent_id, action } => {
            cloud::handle_host_action(state, &agent_id, action).await;
        }
        UiEvent::CloudSetup => cloud::handle_setup(state).await,
        UiEvent::ListSandbox(dir) => cloud::list_sandbox(state, dir),
        UiEvent::ReadSandboxFile(path) => cloud::read_sandbox_file(state, path),
        UiEvent::Integration { id, action } => {
            crate::integrations::act(state.commands.clone(), id, action);
        }
        UiEvent::ResolveQueuePage(request) => {
            crate::event_loop::repo::resolve_queue_page(state, request);
        }
        UiEvent::Vault(action) => {
            crate::integrations::act_on_vault(state.commands.clone(), action);
        }
        UiEvent::WorkflowRequest(request) => {
            crate::event_loop::workflows::handle(state, request).await;
        }
        UiEvent::ReleaseFeed(request) => crate::event_loop::release_feed::handle(state, request),
        UiEvent::SwitchMergeRunner {
            channel_id,
            requested,
        } => {
            request_runner(state, channel_id, requested);
        }
        UiEvent::WatchMergeRunner {
            channel_id,
            on,
            entry,
        } => {
            let watch = crate::event_loop::factory::service::Watch { on, entry };
            crate::event_loop::factory::service::watch_runner(state.commands, channel_id, watch);
        }
        UiEvent::Programmed(aura_ui::events::ProgrammedAction::Stop { code }) => {
            stop_programmed(state, code);
        }
        channel_event => channel(state, channel_event).await,
    }
}

fn request_runner(state: &LoopState<'_>, channel_id: String, requested: Option<bool>) {
    let commands = state.commands.clone();
    let hub = std::sync::Arc::clone(&state.hub);
    tokio::spawn(async move {
        let result = channel_runner(&hub, &channel_id, requested).await;
        let reply = match result {
            Ok(note) => aura_ui::UiCommand::ShowMessage(aura_ui::events::MessageData::new(
                aura_ui::events::MessageRole::System,
                format!("Channel {channel_id}: {note}"),
            )),
            Err(why) => aura_ui::UiCommand::ShowWarning(format!("Channel {channel_id}: {why}")),
        };
        let _ = commands.send(reply).await;
    });
}

async fn channel_runner(
    hub: &crate::event_loop::subagents::AgentHub,
    channel_id: &str,
    requested: Option<bool>,
) -> Result<String, String> {
    let channel = channels::channel_summaries(hub)
        .await
        .map_err(|why| why.to_string())?
        .into_iter()
        .find(|channel| channel.id == channel_id)
        .ok_or_else(|| "Channel is no longer available.".to_string())?;
    let project = channel
        .project
        .filter(|project| !project.folder.is_empty())
        .ok_or_else(|| "Channel has no project checkout.".to_string())?;
    let mut folder = std::path::PathBuf::from(project.folder);
    if let Some(selected) = channel.working_folder {
        folder.push(selected);
    }
    let repo = channels::checkout_top(&folder)
        .await
        .map_err(|why| why.to_string())?
        .ok_or_else(|| format!("{} is not a Git checkout.", folder.display()))?;
    factory::runner::switch_repo(&repo, requested).await
}

/// Making, opening, changing and archiving channels, and `/plan` in a
/// channel's chat.
async fn channel(state: &mut LoopState<'_>, event: UiEvent) {
    match event {
        UiEvent::ChannelProject(event) => project_event(state, event).await,
        UiEvent::CreateChannel {
            slug,
            title,
            description,
            project_id,
            working_folder,
            placement,
            target_branch,
            repo,
        } => {
            let new = aura_store_db::NewChannel {
                slug,
                title,
                description,
                project_id,
                working_folder,
                placement: channels::channel_placement(placement),
                target_branch,
            };
            channels::handle_create(state, new, repo).await;
        }
        UiEvent::OpenChannel(channel_id) => channels::handle_open(state, &channel_id).await,
        UiEvent::CloseChannel => channels::handle_close(state),
        UiEvent::SendToChannel(moved) => channels::handle_move(state, moved).await,
        event @ (UiEvent::LoadOlderMerges { .. } | UiEvent::QueueAction { .. }) => {
            queue_event(state, event);
        }
        event @ UiEvent::UpdateChannel { .. } => update_channel(state, event).await,
        UiEvent::ArchiveChannel(channel_id) => channels::handle_archive(state, &channel_id).await,
        event @ (UiEvent::PlanInChannel { .. } | UiEvent::ReviewPlan(_)) => {
            plan_event(state, event).await;
        }
        // `domain_of` routes no other event here.
        _ => {}
    }
}

/// A channel project's repository edited in Info → Project, and a folder
/// the new-channel form probes.
async fn project_event(state: &mut LoopState<'_>, event: ChannelProjectEvent) {
    match event {
        ChannelProjectEvent::RefreshRepository {
            channel_id,
            candidate,
            repository_id,
        } => {
            let edit = channels::RepositoryEdit {
                channel_id: &channel_id,
                candidate: &candidate,
                repository_id,
            };
            channels::handle_repository_refresh(state, &edit).await;
        }
        ChannelProjectEvent::ProbeCheckout { generation, folder } => {
            let commands = state.commands.clone();
            tokio::spawn(async move {
                let root = channels::checkout_top(&folder).await.ok().flatten();
                let reply = aura_ui::events::ChannelCommand::CheckoutProbed {
                    generation,
                    folder,
                    root,
                };
                let _ = commands.send(aura_ui::UiCommand::Channel(reply)).await;
            });
        }
    }
}

/// The edit form's change of a channel: its slug, title, description,
/// project, placement and target branch.
async fn update_channel(state: &mut LoopState<'_>, event: UiEvent) {
    let UiEvent::UpdateChannel {
        channel_id,
        slug,
        title,
        description,
        project_id,
        working_folder,
        placement,
        target_branch,
    } = event
    else {
        return;
    };
    let edit = channels::ChannelEdit {
        slug,
        title,
        description,
        project_id,
        working_folder,
        placement: channels::channel_placement(placement),
        target_branch,
    };
    channels::handle_update(state, &channel_id, edit).await;
}

/// `/plan` in a channel's chat, and the user's answer to a plan waiting
/// for review there.
async fn plan_event(state: &mut LoopState<'_>, event: UiEvent) {
    match event {
        UiEvent::PlanInChannel {
            agent_id,
            text,
            attachments,
        } => {
            let coordinator = state.agent_or_active(&agent_id);
            channels::plan_in_channel(state, coordinator, text, attachments).await;
        }
        UiEvent::ReviewPlan(answer) => factory::review::answer(state, answer).await,
        _ => {}
    }
}

/// What a channel's QUEUE tab asks: older merges, or a change by hand.
fn queue_event(state: &LoopState<'_>, event: UiEvent) {
    match event {
        UiEvent::LoadOlderMerges { channel_id } => {
            crate::event_loop::factory::service::load_older(&channel_id);
        }
        UiEvent::QueueAction {
            channel_id,
            action,
            id,
        } => crate::event_loop::factory::service::user_act(
            state.commands,
            channel_id,
            &action,
            id.as_deref(),
        ),
        _ => {}
    }
}

fn stop_programmed(state: &LoopState<'_>, code: String) {
    let commands = state.commands.clone();
    tokio::spawn(async move {
        let note = crate::event_loop::programmed::stop(&code).await;
        let message = aura_ui::events::MessageData::new(aura_ui::events::MessageRole::System, note);
        let _ = commands
            .send(aura_ui::UiCommand::ShowMessage(message))
            .await;
    });
}
