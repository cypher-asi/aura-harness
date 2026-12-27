//! UI events for channels, where agents run, cloud machines' files,
//! integrations and workflows.

use crate::event_loop::{channels, cloud, factory, LoopState};
use aura_ui::events::ChannelProjectEvent;
use aura_ui::UiEvent;
use std::sync::Arc;

/// Channels and cloud placement.
pub(super) async fn handle(state: &mut LoopState<'_>, event: UiEvent) {
    match event {
        event @ (UiEvent::SetPlacement { .. }
        | UiEvent::HostAction { .. }
        | UiEvent::CloudSetup
        | UiEvent::CloudMachines(_)) => cloud_event(state, event).await,
        UiEvent::ListSandbox(dir) => cloud::list_sandbox(state, dir),
        UiEvent::ReadSandboxFile(path) => cloud::read_sandbox_file(state, path),
        UiEvent::ReadAgentFile(request) => cloud::read_agent_file(state, request),
        UiEvent::FetchMedia(link) => crate::event_loop::uploads::media::fetch_for_ui(state, link),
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
        UiEvent::Notes(request) => notes_request(state, request).await,
        UiEvent::Github(action) => crate::event_loop::github::handle(state, action),
        UiEvent::SwitchMergeRunner {
            channel_id,
            requested,
            stop_running,
        } => {
            request_runner(state, channel_id, requested, stop_running);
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

/// Where an agent runs, its machine, and the account's machines.
async fn cloud_event(state: &mut LoopState<'_>, event: UiEvent) {
    match event {
        UiEvent::SetPlacement {
            agent_id,
            placement,
        } => cloud::handle_set_placement(state, &agent_id, placement).await,
        UiEvent::HostAction { agent_id, action } => {
            cloud::handle_host_action(state, &agent_id, action).await;
        }
        UiEvent::CloudSetup => cloud::handle_setup(state).await,
        UiEvent::CloudMachines(request) => cloud::handle_account_machines(state, request).await,
        // `handle` routes no other event here.
        _ => {}
    }
}

fn runner_address(
    coordinator: Option<String>,
) -> impl Fn(aura_ui::UiCommand) -> aura_ui::UiCommand + Clone {
    move |command| match &coordinator {
        Some(agent_id) => aura_ui::UiCommand::ForAgent {
            agent_id: agent_id.clone(),
            command: Box::new(command),
        },
        None => command,
    }
}

fn runner_note(name: String) -> impl Fn(String) -> aura_ui::UiCommand + Clone {
    move |text| {
        aura_ui::UiCommand::ShowMessage(aura_ui::events::MessageData::new(
            aura_ui::events::MessageRole::System,
            format!("Merge runner of #{name}: {text}"),
        ))
    }
}

/// `/runner` or the merge runner's menu: what the move waits on and its
/// answer go to the channel's coordinator, whose chat is the channel's.
/// Unaddressed, the desktop gives them to the tab of the session's active
/// agent, which need not be the one showing the channel.
fn request_runner(
    state: &LoopState<'_>,
    channel_id: String,
    requested: Option<bool>,
    stop_running: bool,
) {
    let commands = state.commands.clone();
    let hub = Arc::clone(&state.hub);
    let device = crate::hub_switch::HubSwitch::for_user(Arc::clone(&state.auth));
    tokio::spawn(async move {
        let channels = channels::channel_summaries(&hub).await.unwrap_or_default();
        let channel = channels.iter().find(|channel| channel.id == channel_id);
        let name = channel.map_or(channel_id.clone(), |channel| channel.slug.clone());
        let coordinator = channel
            .map(|channel| channel.coordinator_id.clone())
            .filter(|id| !id.is_empty());
        let agent = coordinator
            .as_deref()
            .and_then(|id| aura_core_types::AgentId::from_hex(id).ok());
        let address = runner_address(coordinator);
        let note = runner_note(name.clone());
        let handover = factory::service::Handover {
            device,
            stop_running,
            boot: aura_engine_cloud::BootReporter::none(),
            say: Box::new({
                let (commands, address, note) = (commands.clone(), address.clone(), note.clone());
                move |text| {
                    if commands.try_send(address(note(text))).is_err() {
                        tracing::warn!("A merge runner move's progress went unshown");
                    }
                }
            }),
        };
        // Slash command and menu dispatch the same event. Keep a single
        // console in the coordinator's chat for the entire cloud request.
        if let (Some(true), Some(agent)) = (requested, agent) {
            let _ = cloud::runner_boot(&hub, agent, async move |boot| {
                let request = factory::service::Handover { boot, ..handover };
                factory::service::switch_runner(&channel_id, requested, Some(request)).await
            })
            .await;
            return;
        }
        let result = factory::service::switch_runner(&channel_id, requested, Some(handover)).await;
        let reply = match result {
            Ok(text) => note(text),
            Err(why) => aura_ui::UiCommand::ShowWarning(format!("Merge runner of #{name}: {why}")),
        };
        if commands.send(address(reply)).await.is_err() {
            tracing::warn!(%channel_id, "The UI is gone; a merge runner answer went unshown");
        }
    });
}

/// Making, opening, changing and archiving channels, and `/plan` in a
/// channel's chat.
/// A Notes request: the service's, but for a new sidekick chat, which
/// the hub starts (an instance of `sidekick`) and the service ties to
/// its note.
async fn notes_request(state: &mut LoopState<'_>, request: aura_ui::events::NotesRequest) {
    let Some(notes) = state.hub.notes.clone() else {
        tracing::debug!("a notes request in a session without Notes");
        return;
    };
    if matches!(
        request,
        aura_ui::events::NotesRequest::Open | aura_ui::events::NotesRequest::SetSync { .. }
    ) {
        notes.set_sign_in(crate::notes::sign_in(&state.auth));
    }
    let aura_ui::events::NotesRequest::NewChat(note) = request else {
        notes.send(request);
        return;
    };
    let placement = crate::event_loop::agents::Placement::Alone;
    if let Some(agent) =
        crate::event_loop::agents::start_instance(state, "sidekick", placement).await
    {
        notes.tie(agent.agent_id(), note);
    }
}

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
