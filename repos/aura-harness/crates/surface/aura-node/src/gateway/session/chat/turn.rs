//! Agent-turn preparation: building the per-turn kernel, prompt and
//! config, then spawning the agent loop.

use super::attachments::build_user_message;
use super::input::TurnInputs;
use super::{AgentTurn, TitleTask};
use crate::gateway::session::helpers;
use crate::gateway::session::{Session, WsContext};
use crate::protocol::{AssistantMessageStart, ErrorMsg, OutboundMessage, UserMessage};
use aura_agent::{
    AgentLoop, AgentLoopConfig, AgentLoopEvent, AgentLoopResult, KernelModelGateway,
    KernelToolGateway, RunOptions,
};
use aura_agent_kernel::Kernel;
use aura_model::Message;
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{error, info};
use uuid::Uuid;

/// Prepared turn-context — the raw materials [`dispatch_turn_to_agent`]
/// needs to spawn the agent loop. `model_gateway` and `tool_gateway` are
/// already wired to the per-turn kernel; `messages` and `tools` are
/// owned snapshots so the spawned task does not borrow `Session`.
struct PreparedTurn {
    model_gateway: KernelModelGateway,
    tool_gateway: KernelToolGateway,
    kernel: Arc<Kernel>,
    config: AgentLoopConfig,
    messages: Vec<Message>,
    tools: Vec<aura_model::ToolDefinition>,
    recorder: Option<Arc<aura_agent_trace::RunRecorder>>,
    title: Option<TitleTask>,
}

/// Prepare and spawn an agent-loop turn as a background task.
pub(super) async fn start_turn(
    session: &mut Session,
    msg: UserMessage,
    outbound_tx: &mpsc::Sender<OutboundMessage>,
    ctx: &WsContext,
) -> Option<AgentTurn> {
    // Phase A: the chat WS is only attached after
    // `prepare_chat_session` has already applied the
    // [`aura_core_protocol::RuntimeRequest`] on the HTTP side, so
    // `session.initialized` is always true here. The previous
    // "not_initialized" error path (which guarded a missing
    // `session_init` first frame) is unreachable under the new
    // two-step exchange.
    let message_id = Uuid::new_v4().to_string();
    let _ = outbound_tx.try_send(OutboundMessage::AssistantMessageStart(
        AssistantMessageStart {
            message_id: message_id.clone(),
        },
    ));

    // Mint the per-turn cancellation token up front so it can be both
    // threaded into the subagent dispatch hook (built during kernel
    // construction) and used to drive the agent loop below. This makes
    // `SpawnRequest.cancellation` carry the parent token so cancelling
    // the parent turn propagates into a `Wait` child.
    let cancel_token = CancellationToken::new();

    let prepared = match prepare_turn_context(session, msg, ctx, outbound_tx, &cancel_token).await {
        Ok(p) => p,
        Err(err) => {
            crate::inbound_console::ws_rejection_line(
                "framing",
                &err.code,
                Some(&format!("session={} {}", session.session_id, err.message)),
            );
            // The turn's start went out, so it ends here.
            helpers::send_turn_error(outbound_tx, &message_id, &err.code, err.message).await;
            return None;
        }
    };

    Some(dispatch_turn_to_agent(
        prepared,
        outbound_tx,
        message_id,
        cancel_token,
    ))
}

/// Build everything the agent loop needs for a single turn:
/// the user `Message` (with optional image attachments), a session-scoped
/// `tool_config` extended with skill grants, the per-turn kernel and its
/// gateways, and the populated `AgentLoopConfig` (system prompt, skills,
/// memory observer).
///
/// Side-effects, in the order the original inline code performed them:
/// 1. `session.messages.push(user_msg)` — append before any potential
///    failure, so the conversation log reflects the user's intent even
///    if the kernel build subsequently errors.
/// 2. `Transaction::user_prompt` — Invariant §2: every user-visible
///    state change must be a transaction committed through the kernel.
///    Record the prompt before the agent loop runs so the record log
///    reflects the turn boundary even if the loop aborts mid-stream.
///
/// Returns `Err(ErrorMsg)` for the two failure modes the caller surfaces
/// over the WebSocket: kernel build failure and user-prompt recording
/// failure. Error codes / messages match the pre-refactor strings exactly.
async fn prepare_turn_context(
    session: &mut Session,
    msg: UserMessage,
    ctx: &WsContext,
    outbound_tx: &mpsc::Sender<OutboundMessage>,
    cancel_token: &CancellationToken,
) -> Result<PreparedTurn, ErrorMsg> {
    require_model(session)?;
    super::disk::guard_disk(ctx).await?;
    let tool_config = skill_tool_config(session, ctx);
    let kernel = build_turn_kernel(session, ctx, &tool_config, outbound_tx, cancel_token).await?;
    // After the kernel: stored attachments go in its agent's workspace.
    // Files the hub sent ahead of the message wait in the data directory.
    let received = super::attachments::received_uploads(&ctx.workspace_base);
    let user = build_user_message(&msg, &kernel.agent_workspace(), &received).await?;
    session.messages.push(user.message);
    // Who the prompt is from, as the hub (or the node's own caller) says;
    // none from callers that don't say.
    let prompt = aura_core_types::PromptPayload {
        attachments: user.attachments,
        origin: msg.origin.clone().map(Into::into),
        ..aura_core_types::PromptPayload::new(msg.content.clone())
    };
    record_user_prompt(&kernel, session, &prompt).await?;

    let model_gateway = KernelModelGateway::new(kernel.clone());
    let tool_gateway = KernelToolGateway::new(kernel.clone());

    let mut config = session.agent_loop_config();
    config.tool_hints = msg.tool_hints;
    if let Some(branch) = ctx.tool_config.push_branch.as_deref() {
        config.system_prompt.push_str(&cloud_git_note(branch));
    }

    // Through the turn's own kernel: a second kernel for the agent would
    // claim the same sequence numbers as this one while the turn writes.
    let title = session.title_model.take().map(|model| {
        TitleTask::spawn(
            KernelModelGateway::new(kernel.clone()),
            config.clone(),
            model,
            msg.content.clone(),
            outbound_tx.clone(),
        )
    });

    apply_subagent_surface(&mut config);
    let has_skills = add_skills_and_memories(session, ctx, &mut config, &msg.content).await;

    let tools = super::tools::turn_tools(session, has_skills, ctx.previews.is_some());
    let messages = session.messages.clone();

    let recorder = helpers::trace_recorder(session, ctx, &config.model);
    if let Some(rec) = &recorder {
        rec.begin_turn(&msg.content);
        config.trace_blobs = rec.blob_store();
    }

    Ok(PreparedTurn {
        model_gateway,
        tool_gateway,
        kernel,
        config,
        messages,
        tools,
        recorder,
        title,
    })
}

/// Give a turn of `session` about `content` its skills, then the agent's
/// memories; whether any skill is active.
async fn add_skills_and_memories(
    session: &Session,
    ctx: &WsContext,
    config: &mut AgentLoopConfig,
    content: &str,
) -> bool {
    // Resolve active skill names before creating the memory observer so we can
    // forward them for procedure extraction.
    let active_skill_names = crate::gateway::session::skills::inject_skills(session, ctx, config);
    let has_skills = !active_skill_names.is_empty();
    // The agent's memories, kernel records in its record on this node.
    let memories = aura_engine::memory::push_memory_index(
        ctx.store.as_ref(),
        session.agent_id,
        &mut config.system_prompt,
    );
    config.memory_chars = memories.len();
    if let Some(ref mm) = ctx.memory_manager {
        attach_memory(mm, (session, ctx), config, content, active_skill_names).await;
    }
    has_skills
}

/// Session-scoped copy of the node tool config, extended with the
/// skill-granted extra paths and commands.
fn skill_tool_config(session: &Session, ctx: &WsContext) -> aura_exec_tools::ToolConfig {
    let mut tool_config = ctx.tool_config.clone();
    let has_sm = ctx.skill_manager.is_some();
    let has_aid = session.skill_agent_id.is_some();
    info!(
        session_id = %session.session_id,
        has_skill_manager = has_sm,
        has_skill_agent_id = has_aid,
        skill_agent_id = ?session.skill_agent_id,
        "Skill permission check starting"
    );
    if let (Some(ref sm), Some(ref agent_id)) = (&ctx.skill_manager, &session.skill_agent_id) {
        if let Ok(mgr) = sm.read() {
            let perms = mgr.agent_permissions(agent_id);
            info!(
                session_id = %session.session_id,
                extra_paths = ?perms.extra_paths,
                extra_commands = ?perms.extra_commands,
                "Skill permissions resolved"
            );
            if !perms.extra_paths.is_empty() {
                tool_config.extra_allowed_paths.extend(perms.extra_paths);
            }
            if !perms.extra_commands.is_empty() && !tool_config.command.command_allowlist.is_empty()
            {
                tool_config
                    .command
                    .command_allowlist
                    .extend(perms.extra_commands);
            }
        }
    }
    tool_config
}

async fn build_turn_kernel(
    session: &Session,
    ctx: &WsContext,
    tool_config: &aura_exec_tools::ToolConfig,
    outbound_tx: &mpsc::Sender<OutboundMessage>,
    cancel_token: &CancellationToken,
) -> Result<Arc<Kernel>, ErrorMsg> {
    match helpers::build_kernel_with_config(
        session,
        ctx,
        tool_config,
        Some(outbound_tx),
        Some(cancel_token),
    )
    .await
    {
        Ok(k) => Ok(k),
        Err(e) => {
            error!(session_id = %session.session_id, error = %e, "Failed to build kernel");
            Err(ErrorMsg {
                code: "kernel_error".into(),
                message: format!("Failed to build kernel: {e}"),
                recoverable: true,
                support_id: None,
            })
        }
    }
}

/// Refuse a turn of `session` whose run request named no model. A node
/// has no default model for chat runs, so the agent loop would fail its
/// first model call with "model name must not be empty"; the turn ends
/// before its prompt is recorded, saying what is missing.
pub(super) fn require_model(session: &Session) -> Result<(), ErrorMsg> {
    if !session.model.trim().is_empty() {
        return Ok(());
    }
    error!(session_id = %session.session_id, "Turn refused: the run request named no model");
    Err(ErrorMsg {
        code: "missing_model".into(),
        message: "This run has no model: its run request set no `model.id`, and a node has no \
                  default model for chat runs. Start the run again with a model."
            .into(),
        recoverable: false,
        support_id: None,
    })
}

pub(super) async fn record_user_prompt(
    kernel: &Kernel,
    session: &Session,
    prompt: &aura_core_types::PromptPayload,
) -> Result<(), ErrorMsg> {
    let tx = aura_core_types::Transaction::user_prompt_with(session.agent_id, prompt);
    if let Err(e) = kernel.process_direct(tx).await {
        error!(
            session_id = %session.session_id,
            error = %e,
            "Failed to record UserPrompt transaction through kernel"
        );
        return Err(ErrorMsg {
            code: "kernel_error".into(),
            message: format!("Failed to record user prompt: {e}"),
            recoverable: true,
            support_id: None,
        });
    }
    Ok(())
}

/// Record the subagent surface (chars + per-entry segments) on `config`.
fn apply_subagent_surface(config: &mut AgentLoopConfig) {
    // Subagent surface is constant for the bundled registry today. The
    // dispatch tool re-emits the registry's name + description per
    // entry on every turn, so the per-turn breakdown attributes those
    // chars to the "Subagents" bucket. Custom registries (e.g. tests)
    // would override this once they're plumbed through `WsContext`.
    let subagent_registry = aura_agent_subagent::registry::SubagentRegistry::bundled();
    config.subagents_chars = aura_agent_subagent::registry::registry_chars(&subagent_registry);
    // Parallel per-subagent text for the context-contents viewer: same
    // registry surface `registry_chars` counts tokens for.
    config.subagents_segments =
        aura_agent_subagent::registry::registry_segments(&subagent_registry);
}

/// Bring the session agent's legacy agent-scope facts into its record,
/// once (`aura_engine::memory::migrate_legacy_facts`).
fn bring_legacy_facts(mm: &aura_context_memory::MemoryManager, session: &Session, ctx: &WsContext) {
    let keeper = aura_engine::memory::KernelMemory::new(aura_engine::memory::MemoryWriter::new(
        ctx.store.clone(),
        None,
    ));
    if let Err(error) = aura_engine::memory::migrate_legacy_facts(
        &keeper,
        ctx.store.as_ref(),
        mm.store().as_ref(),
        session.memory_agent_id(),
        session.agent_id,
    ) {
        tracing::warn!(agent = %session.agent_id, %error, "Could not bring the legacy facts in");
    }
}

/// Inject recalled memory into the system prompt and register the
/// memory turn observer.
async fn attach_memory(
    mm: &Arc<aura_context_memory::MemoryManager>,
    (session, ctx): (&Session, &WsContext),
    config: &mut AgentLoopConfig,
    content: &str,
    active_skill_names: Vec<String>,
) {
    let mem_id = session.memory_agent_id();
    let records = mm.has_fact_sink();
    if records {
        bring_legacy_facts(mm, session, ctx);
        mm.route_facts(mem_id, session.agent_id);
    }
    mm.prepare_context_with_query(
        mem_id,
        &mut config.system_prompt,
        aura_context_memory::MemoryQueryContext {
            text: content.to_owned(),
            active_skills: active_skill_names.clone(),
            access: aura_context_memory::MemoryAccessContext {
                project_id: session.project_id.clone(),
                user_id: (!session.user_id.trim().is_empty()).then(|| session.user_id.clone()),
                include_legacy: false,
            },
            agent_facts_in_record: records,
            ..Default::default()
        },
    )
    .await;
    config.observers.push(
        aura_engine::memory_observer::MemoryTurnObserver::new_with_request_context(
            Arc::clone(mm),
            mem_id,
            aura_context_memory::RefinementRequestContext {
                auth_token: session.auth_token.clone(),
                aura_project_id: session.project_id.clone(),
                aura_agent_id: session.aura_agent_id.clone(),
                aura_session_id: session.aura_session_id.clone(),
                aura_org_id: session.aura_org_id.clone(),
                user_id: (!session.user_id.trim().is_empty()).then(|| session.user_id.clone()),
            },
            active_skill_names,
            Some(session.session_id.clone()),
        ),
    );
}

/// Spawn the agent-loop background task and the matching event-forwarder
/// task, returning the [`AgentTurn`] handle the WebSocket loop polls on.
///
/// Cancellation: a single `CancellationToken` is cloned three times —
/// the original (returned in `AgentTurn`), one moved into the loop
/// future (so cooperative cancellation reaches the model call), and one
/// kept for the post-loop check that flips `timed_out = true` when the
/// run was cancelled rather than completing on its own.
fn dispatch_turn_to_agent(
    prepared: PreparedTurn,
    outbound_tx: &mpsc::Sender<OutboundMessage>,
    message_id: String,
    cancel_token: CancellationToken,
) -> AgentTurn {
    let PreparedTurn {
        model_gateway,
        tool_gateway,
        kernel,
        config,
        messages,
        tools,
        recorder,
        title,
    } = prepared;
    let agent_loop = AgentLoop::new(config);
    let input = TurnInputs::new(&cancel_token);
    let handle = input.handle();

    let cancel_for_loop = cancel_token.clone();
    let cancel_for_check = cancel_token.clone();

    let (event_tx, event_rx) = mpsc::channel::<AgentLoopEvent>(1024);

    let join_handle = tokio::spawn(async move {
        let options = RunOptions {
            event_tx: Some(event_tx),
            cancellation_token: Some(cancel_for_loop),
            handle: Some(&handle),
        };
        let mut result: anyhow::Result<AgentLoopResult> = agent_loop
            .run_with_session(&model_gateway, &tool_gateway, messages, tools, options)
            .await
            .map_err(Into::into);

        if cancel_for_check.is_cancelled() {
            if let Ok(ref mut r) = result {
                r.timed_out = true;
            }
        }
        result
    });

    let outbound_for_stream = outbound_tx.clone();
    let stream_forward_handle = tokio::spawn(helpers::forward_and_record(
        event_rx,
        outbound_for_stream,
        recorder,
    ));

    AgentTurn {
        cancel_token,
        join_handle,
        stream_forward_handle,
        message_id,
        kernel,
        title,
        input,
    }
}

/// What a cloud agent's system prompt says about its git branch.
pub(super) fn cloud_git_note(branch: &str) -> String {
    format!(
        "\n\n<cloud_git>\nYou work on branch `{branch}` of a clone of this project's repository. \
         When your task is done, call git_ship: it commits every change, pulls the merge \
         queue's target branch (the channel's target branch: its setting, else the repo's \
         committed .aura/merge-queue.toml, else origin's default branch), pushes this branch and \
         requests merge queue admission. Only report it queued after confirmation of an entry ID \
         and merged after landing. If the hub reports database recovery, skip automatic shipping \
         and preserve the work. Start each new task \
         with git_start_task: it makes a fresh branch of yours off the latest target, and you \
         may push any branch of yours (`aura/<task>-<your code>`). git_commit and git_push also \
         work. git_push requests queue admission by default. For human review, use git_push \
         with enqueue: false instead of git_ship. Never push other agents' branches or the \
         target, and never merge a PR yourself. If the repo has a \
         `changelog.d/` folder, write your changelog entry as a new file there, named after \
         your branch; never edit CHANGELOG.md. In a repo of projects under `repos/`, a change \
         under `repos/<project>/` writes its entry in `repos/<project>/changelog.d/`; a change \
         to several, one in each.\n</cloud_git>"
    )
}
