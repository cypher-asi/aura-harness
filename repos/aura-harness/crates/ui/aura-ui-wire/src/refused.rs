//! Events the hub never takes from a client: those that would start a
//! process on the hub (`docs/aura-in-the-cloud.md`, P5b and C4).
//!
//! A hub holds every key the user has, so nothing a client sends may run
//! a command next to them. A typed command ([`UiEvent::RunCommand`]) and
//! a chat's live shell ([`UiEvent::Terminal`]) are left out of the wire:
//! [`crate::ClientFrame::Event`] refuses to encode or decode them, and the
//! hub's door checks [`refused_on_hub`] again before an event reaches its
//! session.
//!
//! The match below names every variant, so a new event can't cross the
//! wire until someone decides whether it runs something on the hub.

use aura_ui::UiEvent;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Why the hub never takes `event` from a client; `None` when it may.
// Long only because it names every variant, one per line: that is what
// makes a new event a compile error here until it is decided.
#[allow(clippy::too_many_lines)]
#[must_use]
pub fn refused_on_hub(event: &UiEvent) -> Option<&'static str> {
    match event {
        UiEvent::RunCommand { .. } => {
            Some("typed commands don't run through a hub: it holds your keys")
        }
        UiEvent::Terminal(_) => Some("a terminal doesn't open through a hub: it holds your keys"),
        UiEvent::UserMessage { .. }
        | UiEvent::Approve { .. }
        | UiEvent::ApproveAlways { .. }
        | UiEvent::Deny { .. }
        | UiEvent::SetMode { .. }
        | UiEvent::SetApproval { .. }
        | UiEvent::CycleApproval { .. }
        | UiEvent::TogglePlan { .. }
        | UiEvent::Quit
        | UiEvent::PowerStop { .. }
        | UiEvent::ShowStatus
        | UiEvent::ShowGate
        | UiEvent::ShowHelp
        | UiEvent::ShowHistory { .. }
        | UiEvent::Clear
        | UiEvent::Cancel { .. }
        | UiEvent::SendQueuedNow { .. }
        | UiEvent::RemoveQueued { .. }
        | UiEvent::EditQueued { .. }
        | UiEvent::MoveQueued { .. }
        | UiEvent::SendQueuedItemNow { .. }
        | UiEvent::EditTodo { .. }
        | UiEvent::SendToChannel { .. }
        | UiEvent::StopCommand { .. }
        | UiEvent::NewSession
        | UiEvent::SelectAgent { .. }
        | UiEvent::FocusAgent { .. }
        | UiEvent::RefreshAgents
        | UiEvent::CreateAgent { .. }
        | UiEvent::CreateProject { .. }
        | UiEvent::AddAgentToProject { .. }
        | UiEvent::ReorderProjects { .. }
        | UiEvent::ReorderAgents { .. }
        | UiEvent::ArchiveAgent { .. }
        | UiEvent::RestoreAgent { .. }
        | UiEvent::RetryAgent { .. }
        | UiEvent::RemoveProject { .. }
        | UiEvent::InstantiateDefinition { .. }
        | UiEvent::AddDefinitionToProject { .. }
        | UiEvent::EditDefinition { .. }
        | UiEvent::CreateDefinition { .. }
        | UiEvent::DeleteDefinition { .. }
        | UiEvent::DefinitionEdited { .. }
        | UiEvent::Programmed { .. }
        | UiEvent::LoginCredentials { .. }
        | UiEvent::Logout
        | UiEvent::LinkSubscription { .. }
        | UiEvent::LinkCode { .. }
        | UiEvent::Unlink { .. }
        | UiEvent::RefreshPlanUsage(_)
        | UiEvent::Whoami
        | UiEvent::UnlockKeyring
        | UiEvent::ShowLogPath
        | UiEvent::SelectModel { .. }
        | UiEvent::SetThinking { .. }
        | UiEvent::SetPlanFallback { .. }
        | UiEvent::SetPhoneLink { .. }
        | UiEvent::KillProcess { .. }
        | UiEvent::OpenGraph { .. }
        | UiEvent::OpenFlow { .. }
        | UiEvent::RequestPolicies { .. }
        | UiEvent::ListSandbox { .. }
        | UiEvent::ReadSandboxFile { .. }
        | UiEvent::ReadAgentFile { .. }
        | UiEvent::FetchMedia { .. }
        | UiEvent::LabelStep { .. }
        | UiEvent::ListRuns
        | UiEvent::BuildPlan { .. }
        | UiEvent::Resume { .. }
        | UiEvent::Compact { .. }
        | UiEvent::InitProject { .. }
        | UiEvent::Rewind { .. }
        | UiEvent::Diff { .. }
        | UiEvent::Compare { .. }
        | UiEvent::Bench { .. }
        | UiEvent::Log { .. }
        | UiEvent::Repo { .. }
        | UiEvent::SetPlacement { .. }
        | UiEvent::HostAction { .. }
        | UiEvent::CloudSetup
        | UiEvent::CloudMachines { .. }
        | UiEvent::ChannelProject { .. }
        | UiEvent::CreateChannel { .. }
        | UiEvent::OpenChannel { .. }
        | UiEvent::CloseChannel
        | UiEvent::Integration { .. }
        | UiEvent::Vault { .. }
        | UiEvent::Github { .. }
        | UiEvent::LoadOlderMerges { .. }
        | UiEvent::WatchMergeRunner { .. }
        | UiEvent::ResolveQueuePage { .. }
        | UiEvent::SwitchMergeRunner { .. }
        | UiEvent::QueueAction { .. }
        | UiEvent::UpdateChannel { .. }
        | UiEvent::ArchiveChannel { .. }
        | UiEvent::PlanInChannel { .. }
        | UiEvent::ReviewPlan { .. }
        | UiEvent::WorkflowRequest { .. }
        | UiEvent::ReleaseFeed { .. }
        | UiEvent::Notes { .. }
        | UiEvent::Billing { .. }
        | UiEvent::CondenseNow { .. } => None,
    }
}

/// `serde(with)` for [`crate::ClientFrame::Event`]: an event the hub
/// refuses is neither written nor read.
pub(crate) mod hub_event {
    use super::*;
    use serde::de::Error as _;
    use serde::ser::Error as _;

    pub(crate) fn serialize<S: Serializer>(
        event: &UiEvent,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match refused_on_hub(event) {
            Some(why) => Err(S::Error::custom(why)),
            None => event.serialize(serializer),
        }
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<UiEvent, D::Error> {
        let event = UiEvent::deserialize(deserializer)?;
        match refused_on_hub(&event) {
            Some(why) => Err(D::Error::custom(why)),
            None => Ok(event),
        }
    }
}
