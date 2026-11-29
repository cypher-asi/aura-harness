//! UI events for channels, where agents run, cloud machines' files,
//! integrations and workflows.

use crate::event_loop::{channels, cloud, LoopState};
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
        UiEvent::Workflow { id, action } => {
            crate::workflows::act(state.commands.clone(), id, action);
        }
        UiEvent::WorkflowRequest(request) => workflow_not_yet(state, request).await,
        channel_event => channel(state, channel_event).await,
    }
}

/// Making, opening, changing and archiving channels, and `/plan` in a
/// channel's chat.
async fn channel(state: &mut LoopState<'_>, event: UiEvent) {
    match event {
        UiEvent::CreateChannel {
            slug,
            title,
            description,
            project_id,
            placement,
        } => {
            let new = aura_store_db::NewChannel {
                slug,
                title,
                description,
                project_id,
                placement: channels::channel_placement(placement),
            };
            channels::handle_create(state, new).await;
        }
        UiEvent::OpenChannel(channel_id) => channels::handle_open(state, &channel_id).await,
        UiEvent::CloseChannel => channels::handle_close(state),
        event @ (UiEvent::LoadOlderMerges { .. } | UiEvent::QueueAction { .. }) => {
            queue_event(state, event);
        }
        UiEvent::UpdateChannel {
            channel_id,
            title,
            description,
            project_id,
            placement,
        } => {
            let edit = channels::ChannelEdit {
                title,
                description,
                project_id,
                placement: channels::channel_placement(placement),
            };
            channels::handle_update(state, &channel_id, edit).await;
        }
        UiEvent::ArchiveChannel(channel_id) => channels::handle_archive(state, &channel_id).await,
        UiEvent::PlanInChannel {
            agent_id,
            text,
            images,
        } => {
            let coordinator = state.agent_or_active(&agent_id);
            channels::start_planner(state, coordinator, text, images).await;
        }
        // `domain_of` routes no other event here.
        _ => {}
    }
}

/// The workflow API (`WorkflowRequest`) has no engine yet: its list is
/// empty and anything else is refused, so a UI built against it shows the
/// right thing until runs land (see `docs/workflows.md`). The WORKFLOWS
/// tab's interim interface (`UiEvent::Workflow`) is served by
/// `crate::workflows` meanwhile.
async fn workflow_not_yet(state: &LoopState<'_>, request: aura_ui::events::WorkflowRequest) {
    use aura_ui::events::{WorkflowRequest as R, WorkflowUpdate as U};
    let update = match request {
        R::List => U::SetList(Vec::new()),
        other => U::ActionFailed {
            id: requested_workflow(&other),
            message: "Workflows can't be created or run yet".to_string(),
        },
    };
    let _ = state
        .commands
        .send(aura_ui::UiCommand::WorkflowUpdate(update))
        .await;
}

/// The workflow `request` is about, if one.
fn requested_workflow(
    request: &aura_ui::events::WorkflowRequest,
) -> Option<aura_core_workflows::WorkflowId> {
    use aura_ui::events::WorkflowRequest as R;
    match request {
        R::Open(id) | R::Duplicate(id) | R::Delete(id) => Some(id.clone()),
        R::SaveGraph { id, .. }
        | R::Rename { id, .. }
        | R::SetEnabled { id, .. }
        | R::RunNow { id, .. }
        | R::History { id, .. }
        | R::RotateWebhookSecret { id } => Some(id.clone()),
        R::List | R::Create { .. } | R::CancelRun(_) | R::RunLog(_) => None,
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
