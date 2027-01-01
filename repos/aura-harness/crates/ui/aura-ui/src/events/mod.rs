//! UI event types for communication between UI and kernel.
//!
//! The event system uses channels for bidirectional communication:
//! - `UiEvent`: Events from the UI to the kernel (user actions)
//! - `UiCommand`: Commands from the kernel to the UI (state updates)

mod agent_file;
mod channel_command;
mod channel_move;
mod channel_project;
mod channel_repo;
mod command;
mod condense;
mod event;
mod github;
mod media;
mod notice;
mod power;
mod rewind;
mod terminal;
#[cfg(test)]
mod tests;
mod todo_edit;
mod views;
#[cfg(test)]
mod wire_tests;

pub use crate::benchmarks::{
    arm_letter, cost_per_fix, cost_shares, per_fix_cells, run_order, unpriced_note, BenchArm,
    BenchBaseline, BenchCost, BenchDoing, BenchExample, BenchJudge, BenchLiveRun, BenchPhase,
    BenchProgress, BenchRequest, BenchRun, BenchSession, BenchSpec, BenchStatus, BenchTaskCell,
    BenchTaskRow, BenchTaskSetup, BenchTokens, BenchTurn, BenchVerdict, BenchView, BenchWork,
    UNPRICED_MARK,
};
pub use crate::flow::{FlowBench, FlowKind, FlowLane, FlowNode, FlowUsage};
pub use crate::run_log::{
    LogField, LogRequest, LogRunView, LogSection, LogStatus, LogStepView, LogTurnView, LogView,
};
pub use agent_file::{AgentFileRequest, AgentFileText};
pub use channel_command::ChannelCommand;
pub use channel_move::{moved_content, moved_slug, ChannelMove, MoveItem, MovedTo, MOVED_TO};
pub use channel_project::ChannelProjectEvent;
pub use channel_repo::{parse_repo_url, ChannelRepoSetup, ChannelSetupView, RepoUrlError};
pub use command::UiCommand;
pub use condense::CondenseRequest;
pub use event::UiEvent;
pub use github::GithubAction;
pub use media::MediaFetched;
pub use notice::{ERROR_PREFIX, SUCCESS_PREFIX, WARNING_PREFIX};
pub use power::{BuildCheck, PowerProgress, PowerStop, StopStage};
pub use rewind::RewindScope;
pub use terminal::{TerminalRequest, TerminalUpdate};
pub use todo_edit::{TodoChange, TodoEdit};
pub use views::account::{
    masked_token, LinkedPlanStatus, LinkedPlanView, PlanUsageView, UsageWindowView, ZidAccountView,
};
pub use views::agents::{
    empty_projects, starts_project, AgentDefinitionSummary, AgentSummary, FactoryStage,
    MemberFactoryView, NowLine, ProjectOpened, ProjectSummary, SpawnedByView, StartStep,
};
pub use views::attachments::{
    Attachment, AttachmentData, AttachmentKind, AttachmentView, UploadOutcome, UploadState,
};
pub use views::billing::{
    BillingRequest, BillingSnapshot, BillingUpdate, CreditKind, CreditTransactionView, CreditsView,
    PaymentView, PaymentsView, SubscriptionState, SubscriptionView, UsageView, UsageWindow,
};
pub use views::billing_actions::{ActionOutcome, BillingAction, PaidPlan};
pub use views::boot::{BootHistory, BootLogLine, BootPlanStep, BootStageState, BootUpdate};
pub use views::channels::{
    is_typed_prompt, merge_timeline, nest_members, prompt_key, wants_summary, ChannelPostAuthor,
    ChannelPostView, ChannelProjectView, ChannelSummary, TimelineItem, POST_SUMMARY_MIN_CHARS,
    PROMPT_KEY_BIT,
};
pub use views::hud::{
    ContextView, InstructionFileView, InstructionStatus, JobView, QueuedItemView, TodoProof,
    TodoState, TodoView,
};
pub use views::integrations::{
    IntegrationAction, IntegrationChanges, IntegrationCredentials, IntegrationFieldKind,
    IntegrationFieldValue, IntegrationFieldView, IntegrationNote, IntegrationState,
    IntegrationView, LoginLabels,
};
pub use views::mail::{MailDelivery, MailView, SteeredMail};
pub use views::merge_contents::{EntryCommitView, EntryTodoView};
pub use views::merge_live::{
    CheckView, Death, FeedLineView, FeedTone, LiveUpdate, MergeLiveView, Progress, PulseView,
    Quiet, RunState, RunningTestView, StageView, WaitingView, FEED_LINES, IDLE_AFTER,
    IDLE_STUCK_AFTER, QUIET_AFTER, STUCK_AFTER,
};
pub use views::merge_queue::{
    entry_details_url, parse_entry_details, parse_queue_action, pr_number, queue_action_url,
    HistoryClearedView, MergeEntryView, MergeQueueView, MergeStateView, TreeAtView, TreePlaceView,
    ENTRY_DETAILS_SCHEME, QUEUE_ACTION_SCHEME,
};
pub use views::merge_runner::{MergeRunnerLogs, RunOutput, RunOutputView, RUN_LINES};
pub use views::messages::{
    ActivityData, FileDiffData, MessageData, MessageRole, ModelOptionView, ShownPrompt, ToolData,
};
pub use views::notes::{
    ChangeSource, EntityDetail, NotesRequest, NotesSearch, NotesUpdate, OpenedNoteView, RootSync,
    RootView, SyncStatus,
};
pub use views::plan_review::{
    is_plan_request, plan_request, plan_request_body, PlanDecision, PlanReviewAnswer,
    PlanReviewView, PLAN_REQUEST_WORD,
};
pub use views::plans::{progress_label, PlanView, StepShare, TaskState, TaskView};
pub use views::policies::{PolicyView, ToolPolicyState, ToolPolicyView};
pub use views::processes::{ProcessKind, ProcessStatus, ProcessSummary};
pub use views::programmed::{
    InstanceEvent, InstancePlace, InstanceState, ProgrammedAction, ProgrammedAgent,
    ProgrammedInstance, SYSTEM_ID_PREFIX,
};
pub use views::records::{MemoryLog, PolicyDetail, RecordStatus, RecordSummary, MAX_RECORDS};
pub use views::release_feed::{ReleaseFeedRequest, ReleaseFeedUpdate};
pub use views::target_branch::{TargetBranchSource, TargetBranchView};
pub use views::trace::{TraceNode, TraceNodeStatus};
pub use views::usage::{CallStats, CallUsage, SessionTotals, SourceUsage};
pub use views::vault::{
    RevealedSecret, VaultAction, VaultAuditRow, VaultAuditView, VaultCloud, VaultEntryState,
    VaultEntryView, VaultKind, VaultView,
};
pub use views::workflow_api::{
    IgnitionKind, IgnitionSummary, SaveRejection, WorkflowDetail, WorkflowRequest, WorkflowSummary,
    WorkflowUpdate,
};
pub use views::workflows::{WorkflowIgnition, WorkflowRun, WorkflowRunStatus, WorkflowView};
