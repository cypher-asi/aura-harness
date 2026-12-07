/// Git tools that operate purely on the local workspace and never
/// reach a remote. Safe to set `on` for any automaton
/// that already has write access to the workspace — the mutation is
/// contained by the `GitExecutor` workspace-escape checks.
pub const GIT_LOCAL_TOOL_NAMES: &[&str] = &["git_commit"];

/// Git tools that talk to a remote: they push to the workspace's
/// `origin` with git's configured credentials (`git_ship` also fetches
/// from it). Without a remote they fail (`git_ship` then only commits
/// and queues the local branch); they should usually stay ask-gated by
/// the caller's tri-state tool policy so an agent does not push to an
/// upstream unasked.
pub const GIT_REMOTE_TOOL_NAMES: &[&str] = &["git_push", "git_commit_push", "git_ship"];

/// The full set of git tool names registered by this module.
pub const GIT_TOOL_NAMES: &[&str] = &[
    "git_commit",
    "git_push",
    "git_commit_push",
    "git_ship",
    "git_start_task",
    "git_checkpoint",
];
