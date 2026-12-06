//! What the app is doing, as [`App::state`](super::App::state) says it.

/// Application state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppState {
    /// Ready for input
    #[default]
    Idle,
    /// Processing a request (model thinking)
    Processing,
    /// Waiting for user approval
    AwaitingApproval,
    /// Displaying help
    ShowingHelp,
    /// Login flow: waiting for email
    LoginEmail,
    /// Login flow: waiting for password
    LoginPassword,
    /// Plan link flow: waiting for the pasted sign-in code
    LinkCode,
    /// The Integrations panel asked for a key or a setting's value
    IntegrationInput,
    /// The WORKFLOWS app asked for a name, or whether to delete one
    WorkflowInput,
    /// The input asks for the path of a file to attach
    AttachPath,
    /// Model selector overlay is open
    SelectingModel,
    /// Folder browser for a new project is open
    SelectingFolder,
    /// A project's details are shown over the screen
    ShowingProjectInfo,
    /// Showing what fills the context window
    ShowingContext,
    /// The image viewer is open over the screen
    ShowingImage,
    /// A dialog that makes or changes something is open: a channel, a
    /// project, a permanent agent, a workflow or a vault secret
    Form,
    /// A plan the chat's plan card opened is shown over the screen
    ShowingPlan,
    /// A QUEUE entry's details are shown over the screen
    ShowingMergeEntry,
    /// A channel member's card is shown over the chat
    ShowingMemberCard,
}
