//! The tools a channel coordinator's turns offer ([`COORDINATOR_TOOLS`]),
//! and the names of those only coordinators have.

use aura_exec_tools::agents::get_agent_state::GET_AGENT_STATE_TOOL_NAME;
use aura_exec_tools::agents::list_agents::LIST_AGENTS_TOOL_NAME;
use aura_exec_tools::agents::send_to_agent::SEND_TO_AGENT_TOOL_NAME;
use aura_exec_tools::todo::{ASSIGN_TOOL_NAME, TODO_WRITE_TOOL_NAME};

/// The tools a coordinator's turns offer, whatever its definition lists:
/// focused sandboxed lookups for direct answers, plus orchestration.
pub const COORDINATOR_TOOLS: &[&str] = &[
    "read_file",
    "search_code",
    ASSIGN_TOOL_NAME,
    QUEUE_STATUS_TOOL_NAME,
    CHANNEL_TASKS_TOOL_NAME,
    "queue_requeue",
    "queue_cancel",
    "queue_prioritize",
    "queue_unpark",
    "queue_hold",
    "queue_resume",
    QUEUE_LEASE_TOOL_NAME,
    QUEUE_RELEASE_LEASE_TOOL_NAME,
    "cloud_status",
    "cloud_replace",
    MEMBER_LOG_TOOL_NAME,
    MANAGE_MEMBERS_TOOL_NAME,
    CHECKPOINT_NOW_TOOL_NAME,
    UNSAVED_WORK_TOOL_NAME,
    RECOVER_WORK_TOOL_NAME,
    REFRESH_SIGN_IN_TOOL_NAME,
    LOCAL_GIT_TOOL_NAME,
    QUEUE_RUNNER_TOOL_NAME,
    SEND_TO_AGENT_TOOL_NAME,
    LIST_AGENTS_TOOL_NAME,
    "list_models",
    "select_model",
    GET_AGENT_STATE_TOOL_NAME,
    TODO_WRITE_TOOL_NAME,
];

/// The tools a lead's turns offer: a coordinator's for its own team, but
/// none that acts on the whole channel (the merge queue's entries, the
/// user's checkout), which stays with the channel's coordinator.
pub const LEAD_TOOLS: &[&str] = &[
    ASSIGN_TOOL_NAME,
    QUEUE_STATUS_TOOL_NAME,
    CHANNEL_TASKS_TOOL_NAME,
    QUEUE_LEASE_TOOL_NAME,
    "cloud_status",
    "cloud_replace",
    MEMBER_LOG_TOOL_NAME,
    MANAGE_MEMBERS_TOOL_NAME,
    CHECKPOINT_NOW_TOOL_NAME,
    UNSAVED_WORK_TOOL_NAME,
    RECOVER_WORK_TOOL_NAME,
    SEND_TO_AGENT_TOOL_NAME,
    LIST_AGENTS_TOOL_NAME,
    "list_models",
    "select_model",
    GET_AGENT_STATE_TOOL_NAME,
    TODO_WRITE_TOOL_NAME,
];

/// A coordinator's read-only view of its channel's merge queue.
pub const QUEUE_STATUS_TOOL_NAME: &str = "queue_status";

/// A coordinator's read of its channel's queue's landing lease in detail.
pub const QUEUE_LEASE_TOOL_NAME: &str = "queue_lease";

/// A coordinator's release of a stale landing lease, with its reason.
pub const QUEUE_RELEASE_LEASE_TOOL_NAME: &str = "queue_release_lease";

/// Query or change the runner for the channel's merge queue.
pub const QUEUE_RUNNER_TOOL_NAME: &str = "queue_runner";

/// A coordinator's read-only view of its channel's tasks and plans.
pub const CHANNEL_TASKS_TOOL_NAME: &str = "channel_tasks";

/// A coordinator's read of its members' recent turns and logs.
pub const MEMBER_LOG_TOOL_NAME: &str = "member_log";

/// A coordinator's archive, restore, stop, retry and plan fallback of its
/// members.
pub const MANAGE_MEMBERS_TOOL_NAME: &str = "manage_members";

/// A coordinator's fix of the plan sign-in on every cloud machine: check
/// each account, set the machines' secrets again, and bring the members
/// waiting for a sign-in back a few at a time.
pub const REFRESH_SIGN_IN_TOOL_NAME: &str = "refresh_sign_in";

/// A local coordinator's view and steering of the user's checkout: its
/// sync with origin, and a member's branch checked out for review.
pub const LOCAL_GIT_TOOL_NAME: &str = "local_git";

/// A coordinator's checkpoint of a member's unshipped work, answered once
/// confirmed on the remote.
pub const CHECKPOINT_NOW_TOOL_NAME: &str = "checkpoint_now";

/// A coordinator's list of its members with work not checkpointed.
pub const UNSAVED_WORK_TOOL_NAME: &str = "unsaved_work";

/// A coordinator's list of a member's checkpoints and kept worktrees, and
/// the restore of one.
pub const RECOVER_WORK_TOOL_NAME: &str = "recover_work";
