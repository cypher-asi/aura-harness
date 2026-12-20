use super::*;

/// What `workspace` holds now, when it is in a git repository, so a
/// failed attempt's changes (shell commands' included) can be undone.
pub(super) async fn snapshot_workspace(workspace: PathBuf) -> Option<changes::Snapshot> {
    let taken = tokio::task::spawn_blocking(move || changes::snapshot(&workspace)).await;
    match taken {
        Ok(Ok(snapshot)) => snapshot,
        Ok(Err(e)) => {
            warn!(error = %e, "Could not snapshot the workspace; only file tool changes will be undone");
            None
        }
        Err(e) => {
            warn!(error = %e, "Workspace snapshot task failed");
            None
        }
    }
}

/// Put the workspace back as `snapshot` recorded it.
pub(super) async fn restore_workspace(snapshot: changes::Snapshot) {
    match tokio::task::spawn_blocking(move || snapshot.restore()).await {
        Ok(Ok(restored)) => {
            for path in &restored.blocked {
                warn!(path = %path.display(), "Could not undo a failed subtask's change: a folder with ignored files is in the way");
            }
            info!(
                written = restored.written.len(),
                removed = restored.removed.len(),
                "Undid a failed subtask's changes to the workspace"
            );
        }
        Ok(Err(e)) => {
            warn!(error = %e, "Could not undo a failed subtask's changes to the workspace");
        }
        Err(e) => warn!(error = %e, "Workspace restore task failed"),
    }
}

impl Drop for WriteSlot<'_> {
    fn drop(&mut self) {
        let mut writing = lock(&self.hub.writing);
        for agent in &self.holders {
            writing.remove(agent);
        }
    }
}

/// Whether subtasks of `definition` only read: it lists its tools and
/// none of them changes files. They run side by side; the others claim
/// part of their workspace ([`super::write_claims`]).
pub(super) fn reads_only(definition: &AgentDefinition) -> bool {
    definition
        .tools
        .as_ref()
        .is_some_and(|tools| tools.iter().all(|tool| aura_gate::lead::keeps_tool(tool)))
}

/// What a subtask is told `left` before its time is up.
pub(super) fn wrap_up_notice(left: Duration) -> String {
    format!(
        "About {} minutes are left for this task. Start no new checks: reply now with \
         what you found, and say what you did not get to.",
        left.as_secs() / 60
    )
}

/// What `parent` is told when its background agent `name` finishes,
/// having pushed `pushed` (`None`: not known, see
/// [`super::task_run::TaskReport::pushes`]).
pub(super) fn task_notice(
    parent: AgentId,
    name: &str,
    (todo, pushed): (Option<&str>, Option<&[String]>),
    outcome: Result<String, String>,
) -> Notice {
    let report = |ok| {
        todo.map(|todo| format!("\n\n{}", task_report_line(todo, ok, pushed)))
            .unwrap_or_default()
    };
    match outcome {
        Ok(reply) => Notice {
            to: parent,
            shown: format!("{name} finished its background task"),
            prompt: format!(
                "{name} finished the task you gave it in the background. Its reply:\n\n{}{}",
                aura_ui::inbox::quote_body(&reply),
                report(true)
            ),
            inbox: None,
            topic: None,
            urgent: false,
        },
        Err(reason) => Notice {
            to: parent,
            shown: format!("{name} did not finish its background task: {reason}"),
            prompt: format!(
                "{name} did not finish the task you gave it in the background: {reason}{}",
                report(false)
            ),
            inbox: None,
            topic: None,
            urgent: false,
        },
    }
}

/// `task` tool schema listing the current permanent agents, or `None` when
/// there are none to spawn. The channel coordinator is never listed: only
/// channels create its instances.
#[must_use]
pub fn task_tool_definition(definitions: &AgentDefinitions) -> Option<ToolDefinition> {
    let spawnable: Vec<&AgentDefinition> = definitions
        .all()
        .iter()
        .filter(|d| d.takes_work())
        .collect();
    if spawnable.is_empty() {
        return None;
    }
    let names: Vec<&str> = spawnable.iter().map(|d| d.name.as_str()).collect();
    let catalog: Vec<String> = spawnable.iter().map(|d| catalog_entry(d)).collect();
    Some(ToolDefinition::new(
        TASK_TOOL_NAME,
        task_tool_description(&catalog),
        task_tool_schema(&names),
    ))
}

/// The `task` tool's description, ending with the agents' `catalog`.
fn task_tool_description(catalog: &[String]) -> String {
    format!(
        "Spawn the permanent agent best suited to a task and wait for its final reply. \
         Pick it by matching the job against the descriptions below. \
         It works in the same workspace but with its own rules, tools and \
         context, so give it a complete, self-contained prompt. With \
         spawn_mode `detached` the call returns at once and the agent's \
         reply arrives later as a message, so you can keep working or \
         start several agents side by side. Agents that only read run side by \
         side. Agents that edit files run side by side when each call lists the \
         `paths` it changes (or does a todo that lists them) and those share no \
         file; otherwise they run one at a time. Give `check` a command \
         (such as a focused test) to run when the agent finishes: its exit status \
         says whether the task passed, and you get the agent's summary, the files \
         it changed and the check's result back.\n\
         Permanent agents:\n{}",
        catalog.join("\n")
    )
}

/// The `task` tool's input schema, offering the agents `names`.
fn task_tool_schema(names: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "subagent_type": {
                "type": "string",
                "enum": names,
                "description": "Name of the permanent agent to spawn."
            },
            "prompt": {
                "type": "string",
                "description": "Everything the agent needs to know to do the task."
            },
            "description": {
                "type": "string",
                "description": aura_exec_tools::agents::TASK_DESCRIPTION_HELP
            },
            "spawn_mode": {
                "type": "string",
                "enum": ["wait", "detached"],
                "description": "`wait` (default) blocks until the agent replies; `detached` runs it in the background."
            },
            "check": {
                "type": "string",
                "description": "Command run in the workspace when the agent finishes, such as `cargo test -p parser`; exit status 0 means the task passed."
            },
            "todo_id": {
                "type": "string",
                "description": "Id of the todo this task does. The todo shows the agent and goes in progress now; when the agent reports back it is marked done, or pending again when the task failed."
            },
            "paths": {
                "type": "array",
                "items": { "type": "string" },
                "description": aura_exec_tools::agents::task::TASK_PATHS_HELP
            }
        },
        "required": ["subagent_type", "prompt"]
    })
}

/// `- name: description (model: m; tools: a, b)`: one agent of the `task`
/// tool's catalog, with what it runs on when that is set.
pub(super) fn catalog_entry(definition: &AgentDefinition) -> String {
    let mut facts = Vec::new();
    if let Some(model) = &definition.model {
        facts.push(format!("model: {model}"));
    }
    if let Some(tools) = definition.tools.as_ref().filter(|tools| !tools.is_empty()) {
        facts.push(format!("tools: {}", tools.join(", ")));
    }
    let mut entry = format!("- {}: {}", definition.name, definition.description);
    if !facts.is_empty() {
        entry.push_str(&format!(" ({})", facts.join("; ")));
    }
    entry
}

/// `assign` tool schema for a channel coordinator, listing the permanent
/// agents a new member can be an instance of, or `None` when there are
/// none.
#[must_use]
pub fn assign_tool_definition(definitions: &AgentDefinitions) -> Option<ToolDefinition> {
    let roles: Vec<&AgentDefinition> = definitions
        .all()
        .iter()
        .filter(|d| d.takes_work())
        .collect();
    if roles.is_empty() {
        return None;
    }
    let names: Vec<&str> = roles.iter().map(|d| d.name.as_str()).collect();
    let catalog: Vec<String> = roles.iter().map(|d| catalog_entry(d)).collect();
    Some(ToolDefinition::new(
        ASSIGN_TOOL_NAME,
        format!(
            "For a fix or tweak, target the existing member only by `to` (its code); \
             omit `agent` and `placement` or set them to null. For a new task, target \
             only `agent` (a permanent agent); omit `to` or set it to null. The new \
             member is archived when done. The call returns at once; the member's \
             report arrives in your inbox. Brief the goal, the context and what done \
             looks like. How the agent works, subagents included, is its call. For a \
             new member, omit `placement` or set it to null to inherit the channel's \
             setting, or set `placement` explicitly: `cloud` for heavy or long work, \
             `local` for work that needs this computer. In a cloud-only channel, never \
             use `local`. A member keeps its placement. Work for a busy member (`to`) reaches it as \
             `delivery` says: `inject` adds it to its running turn at its next step, \
             for a correction or clarification of the task it is on (the default for \
             a member working on your task); `interrupt` stops that turn and starts \
             again on this, only when its current direction is wrong and every further \
             step is waste; `queue` waits until its turn ends.\n\
             Permanent agents:\n{}",
            catalog.join("\n")
        ),
        assign_tool_schema(&names),
    ))
}

fn attachment_paths_schema() -> serde_json::Value {
    serde_json::json!({
        "type": ["array", "null"],
        "items": { "type": "string" },
        "description": "Exact workspace paths of received attachments to give the member, one .aura/uploads/<id>/<name> string per file."
    })
}

fn placement_schema() -> serde_json::Value {
    serde_json::json!({
        "type": ["string", "null"],
        "enum": ["local", "cloud", null],
        "description": "Where a new member runs: `local` on this computer or `cloud` on its own cloud machine. Omit or set to null to inherit the channel's setting. Never use `local` in a cloud-only channel. With `to`, omit or set to null: an existing member keeps its placement."
    })
}

/// The `assign` tool's input schema, offering the permanent agents
/// `names` to start new members from.
fn assign_tool_schema(names: &[&str]) -> serde_json::Value {
    let agents: Vec<_> = names.iter().copied().map(Some).chain([None]).collect();
    serde_json::json!({
        "type": "object",
        "properties": {
            "to": {
                "type": ["string", "null"],
                "description": "Code of the existing member whose work needs a fix or tweak, such as `REN4`. Omit or set to null for a new member."
            },
            "agent": {
                "type": ["string", "null"],
                "enum": agents,
                "description": "Permanent agent to start a new member from. Omit or set to null for an existing member."
            },
            "subject": {
                "type": "string",
                "description": "A few words naming the work, shown in inboxes and the channel."
            },
            "prompt": {
                "type": "string",
                "description": "The brief: the goal, the context and what done looks like."
            },
            "todo_id": {
                "type": ["string", "null"],
                "description": "Id of the todo this work does. The todo shows the agent and goes in progress now; the agent's report marks it done, or pending again when the work failed. Giving a todo to another member takes it back from the one that had it, if it hadn't started."
            },
            "fresh": {
                "type": ["boolean", "null"],
                "description": "Start the member on a fresh conversation (true) or carry its conversation on (false, the default): a fix or tweak builds on what it did. Its memories, plans and workspace stay either way. Fresh work is a new task, which the member plans first; work that carries on starts in build mode, and the member plans it only when it judges it needs a plan."
            },
            "attachments": attachment_paths_schema(),
            "withdraw": {
                "type": ["boolean", "null"],
                "description": "Take back the work given to the member in `to` that it hasn't started, instead of assigning more: it won't start. Work already under way is not stopped. A member still starting whose only work this was stops starting. `subject` and `prompt` may then say why."
            },
            "delivery": {
                "type": ["string", "null"],
                "enum": ["inject", "interrupt", "queue", null],
                "description": "How the work reaches a member in `to` that is busy: `inject` into its running turn at its next step (corrections and clarifications of the task it is on), `interrupt` its turn and restart on this (its direction is wrong), or `queue` until its turn ends. Default: `inject` while it works on a task of yours, `queue` otherwise. A member that isn't working starts at once. `fresh` work is always queued."
            },
            "placement": placement_schema(),
            "plan_only": {
                "type": ["boolean", "null"],
                "description": "Plan only, for the user's `/plan` request: the member writes its plan and stops, and the plan waits in your chat for the user's review. Only the user starts its build. Work you assign in a turn that started from `/plan` is plan only anyway. Without it, a member is never held in plan mode: it builds its plan right after writing it, and can leave plan mode on its own."
            }
        },
        "required": ["subject", "prompt"]
    })
}

/// The tools out of `tools` an instance of `definition` gets: the ones
/// its file allows, and the ones it never needs to name. Planning and job
/// tools only touch the agent's own state. A top-level agent also keeps
/// `task` and its inbox: whether it hands work to subagents or settles
/// details with its peers is its own call.
pub(super) fn definition_tools(
    definition: &AgentDefinition,
    tools: &[ToolDefinition],
    top_level: bool,
) -> Vec<ToolDefinition> {
    let mut kept = definition.filter_tools(tools);
    let runs_commands = kept.iter().any(|t| t.name == "run_command");
    let always = |tool: &ToolDefinition| {
        tool.name == TODO_WRITE_TOOL_NAME
            || (runs_commands
                && (tool.name == JOB_OUTPUT_TOOL_NAME || tool.name == JOB_KILL_TOOL_NAME))
            || (top_level && (tool.name == TASK_TOOL_NAME || is_inbox_tool(&tool.name)))
    };
    let extra: Vec<ToolDefinition> = tools
        .iter()
        .filter(|tool| always(tool) && !kept.iter().any(|t| t.name == tool.name))
        .cloned()
        .collect();
    kept.extend(extra);
    kept
}

/// Processes tab row for the `task` spawn running as `child`, asked
/// `prompt`.
pub(super) fn task_summary(
    request: &SubagentDispatchRequest,
    prompt: &str,
    name: &str,
    definition: &str,
    child: AgentId,
    model: &str,
) -> ProcessSummary {
    let owner = request.parent_agent_id;
    ProcessSummary {
        id: task_id(child),
        kind: ProcessKind::Task,
        label: format!("{name} ({definition})"),
        detail: prompt.to_string(),
        status: ProcessStatus::Running,
        owner_agent_id: owner.to_hex(),
        owner_name: String::new(),
        parent_chain: request
            .parent_chain
            .iter()
            .filter(|id| **id != owner)
            .map(AgentId::to_hex)
            .collect(),
        started_ms: now_ms(),
        tool_use_id: request.tool_call_id.clone(),
        model: Some(model.to_string()),
        jump_agent_id: child.to_hex(),
        killable: true,
        ..ProcessSummary::default()
    }
}

/// Runs `task` calls by spawning permanent agents.
pub(super) struct TerminalSubagentDispatcher {
    pub(super) hub: Weak<AgentHub>,
}

#[async_trait]
impl SubagentDispatchHook for TerminalSubagentDispatcher {
    async fn dispatch(&self, request: SubagentDispatchRequest) -> Result<SubagentResult, String> {
        let Some(hub) = self.hub.upgrade() else {
            return Ok(SubagentResult::rejected(
                "task: the terminal is shutting down",
            ));
        };
        hub.spawn(request).await
    }
}
