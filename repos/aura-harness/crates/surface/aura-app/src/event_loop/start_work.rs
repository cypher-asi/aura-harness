//! Starting an agent's work: opening its session, setting up the turn
//! and handing it to a background task.

use super::agent_events::AgentUi;
use super::gate::turn::{GateTurn, Routing};
use super::steering::Steering;
use super::turns::{self, Prompt, Task, Work};
use super::{agents, channels, handlers, modes, plan_mode, subagents, titles, trace};
use super::{AgentSession, LoopState};
use aura_agent::AgentLoop;
use aura_agent_trace::RunRecorder;
use aura_core_types::{AgentId, RouteReason};
use aura_model::model_catalog::local_model_name;
use aura_model::ToolDefinition;
use aura_ui::events::{ProcessSummary, ShownPrompt};
use aura_ui::{PermissionMode, UiCommand};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

/// A task ready to run, with what the loop tracks about it while it runs.
struct Launch {
    task: Task,
    steering: Option<Steering>,
    row: Option<ProcessSummary>,
}

/// Run `work` on `agent_id` in the background.
pub(super) async fn start_work(state: &mut LoopState<'_>, agent_id: AgentId, work: Work) {
    if state.hub.inbox.is_stopped(agent_id) || super::cloud_mode::refuse_run(state, agent_id).await
    {
        return;
    }
    let ui = AgentUi::new(state.commands.clone(), agent_id);
    let Some(mut session) = take_session(state, agent_id, &ui).await else {
        return;
    };

    // Its work runs again: a restore no longer has it pending, nor is a
    // sub-agent whose report was delivered archived under it.
    state.hub.factory_flows.note_started(agent_id);
    state.hub.factory_flows.work_came(agent_id);
    // A session opened from the record has a kernel built in the startup
    // mode; the agent's own mode decides its calls.
    modes::apply(
        &session.kernel,
        state.hub.permissions_of(agent_id),
        &state.hub.tool_names(),
    );
    let Some(work) = plan_work(state, &mut session, agent_id, work).await else {
        state.idle.insert(agent_id, session);
        return;
    };
    let ui = ui.with_shown(state.hub.record_panel.clone());
    let cancel = CancellationToken::new();
    let launch = match work {
        Work::Prompt { prompt, shown } => {
            super::inbox::fresh::take_up_local(state, &mut session, agent_id, &prompt.text).await;
            match turn_task(state, &mut session, &ui, &cancel, prompt, shown).await {
                Ok(launch) => launch,
                Err(why) => {
                    state.idle.insert(agent_id, session);
                    super::inbox::give_up_unstarted(state, agent_id, &why);
                    return;
                }
            }
        }
        Work::Command { command, cols } => Launch {
            task: Task::Command {
                command,
                cols,
                terminals: Arc::clone(&state.terminals),
            },
            steering: None,
            row: None,
        },
        Work::Compact { focus } => compact_task(state, &session, focus),
        Work::Build { .. } => return,
    };
    run_launch(state, session, launch, ui, cancel).await;
}

/// Start `launch`, the task of `session`'s work, streaming into `ui`
/// until `cancel` stops it, and note that the agent is running.
async fn run_launch(
    state: &mut LoopState<'_>,
    session: AgentSession,
    launch: Launch,
    ui: AgentUi,
    cancel: CancellationToken,
) {
    let agent_id = session.agent_id();
    if let Some(row) = launch.row {
        state.processes.start(row, Some(cancel.clone()));
    }
    state.hub.start_running(
        agent_id,
        Arc::clone(&session.kernel),
        cancel.clone(),
        launch.steering,
    );
    // Opening the agent mid-turn shows the plan its turn works on.
    state
        .hub
        .set_turn_plan(agent_id, session.active_plan.clone());
    state.in_flight += 1;
    turns::spawn(session, launch.task, ui, cancel, state.work_done.clone());
    agents::send_agent_list(state).await;
}

/// The idle session of `agent_id`, or one opened from the record; `None`
/// after telling `ui` why it couldn't be opened, and those waiting on
/// the agent's work ([`super::inbox::give_up_unstarted`]).
async fn take_session(
    state: &mut LoopState<'_>,
    agent_id: AgentId,
    ui: &AgentUi,
) -> Option<AgentSession> {
    match state.idle.remove(&agent_id) {
        Some(session) => Some(session),
        None => match agents::open_session(state, agent_id) {
            Ok(session) => Some(session),
            Err(problem) => {
                let why = format!("its session could not be opened: {problem}");
                super::inbox::give_up_unstarted(state, agent_id, &why);
                ui.send(UiCommand::ShowError(problem)).await;
                ui.send(UiCommand::Complete).await;
                None
            }
        },
    }
}

/// `work` with plan mode applied: a message asking to build the plan, or
/// a build, becomes the build turn; `None` when nothing is left to run.
async fn plan_work(
    state: &mut LoopState<'_>,
    session: &mut AgentSession,
    agent_id: AgentId,
    work: Work,
) -> Option<Work> {
    // A new task of a channel member plans first, rather than building
    // or carrying on an old plan.
    if let Work::Prompt { prompt, .. } = &work {
        if super::factory::hooks::plan_first(state, session, prompt).await {
            return Some(work);
        }
    }
    match work {
        Work::Prompt { prompt, shown }
            if plan_mode::asks_to_build(
                &prompt,
                session.active_plan.as_deref(),
                session.building_plan,
            ) =>
        {
            info!(%agent_id, text = %prompt.text, "Message asks to build the plan");
            build_work(state, session, None, shown).await
        }
        Work::Build { path } => build_work(state, session, path, false).await,
        Work::Prompt { prompt, shown } => {
            let prompt = plan_mode::continue_open_plan(state, session, prompt).await;
            Some(Work::Prompt { prompt, shown })
        }
        other => Some(other),
    }
}

/// The turn task for `prompt`; why not, after telling `ui`, when it
/// can't start.
async fn turn_task(
    state: &mut LoopState<'_>,
    session: &mut AgentSession,
    ui: &AgentUi,
    cancel: &CancellationToken,
    mut prompt: Prompt,
    shown: bool,
) -> Result<Launch, String> {
    let agent_id = session.agent_id();
    info!(%agent_id, text = %prompt.text, "Processing user message");
    state.hub.factory_flows.note_prompt(agent_id, &prompt.text);
    for problem in subagents::lock(&state.hub.definitions).reload() {
        warn!(%problem, "Skipping agent definition");
    }
    if let Some(why) = unstartable(state, ui, agent_id).await {
        return Err(why);
    }
    super::swarm_log::turn_started(&state.hub, agent_id, &prompt, false);
    // What it owes waits on this turn now, not on the user.
    state.hub.inbox.unpark(agent_id);
    state.hub.standing.started(agent_id);
    prompt.preamble = turn_preamble(state, session, &prompt).await;
    ui.send(UiCommand::TurnStarted {
        prompt: (!shown).then(|| ShownPrompt::new(prompt.text.clone(), prompt.origin.clone())),
    })
    .await;
    let models = state.dispatch_models(agent_id);
    let (agent_loop, tools, recorder, lead) = prepare_turn(state, session, &models).await;
    if let Some(rec) = &recorder {
        rec.begin_turn(&prompt.text);
    }
    let row = Some(handlers::turn_summary(
        agent_id,
        &prompt.text,
        &agent_loop.config().model,
    ));
    let turn_steering = Steering::new(cancel);
    let steering = Some(turn_steering.clone());
    spawn_title(state, session, &agent_loop, &prompt);
    let task = Task::Turn {
        prompt: Box::new(prompt),
        planning: state.hub.mode_of(agent_id) == PermissionMode::Plan,
        agent_loop: Box::new(agent_loop),
        tools,
        steering: turn_steering,
        limits: state.hub.long_run,
        recorder,
        gate: gate_turn(state, &models, lead).map(Box::new),
        routing: Box::new(routing(&models)),
        uploads: super::uploads::store(&state.hub),
    };
    Ok(Launch {
        task,
        steering,
        row,
    })
}

/// The preamble of `session`'s turn for `prompt`: member status, open
/// todos and the channel digest. They ride in the prompt rather than the
/// system prompt, which stays the same between turns so the provider's
/// prompt cache covers it; they change every turn. The next turn strips
/// the stored copy.
async fn turn_preamble(
    state: &LoopState<'_>,
    session: &AgentSession,
    prompt: &Prompt,
) -> Option<String> {
    let agent_id = session.agent_id();
    let status = channels::members_now(&state.hub, agent_id);
    let digest = if prompt.mentions {
        channels::take_digest(&state.hub, agent_id).await
    } else {
        None
    };
    let todos = channels::runs_members(session.definition.as_deref())
        .then(|| {
            let on_it = channels::members_on_todos(&state.hub, agent_id);
            channels::open_todos_block(&session.todos, &on_it)
        })
        .flatten();
    let preamble = channels::join_preamble([status, todos, digest]);
    let preamble = crate::notes::with_chat_note(state.hub.notes.as_ref(), agent_id, preamble);
    // Its work was restored on a new machine or worktree: it hears so first.
    match (super::checkpoints::restore::take_note(agent_id), preamble) {
        (Some(note), Some(rest)) => Some(format!("{note}\n{rest}")),
        (note, rest) => note.or(rest),
    }
}

/// Why a turn of `agent_id` can't start, after telling `ui`: its local
/// model isn't running, or the store refuses it (the agent is read-only
/// on this device, or too much waits to sync to Postgres).
async fn unstartable(state: &mut LoopState<'_>, ui: &AgentUi, agent_id: AgentId) -> Option<String> {
    // A local model with no server used to sit there until the
    // 10-minute request timeout; the probe answers in well under a
    // second.
    if local_model_unavailable(state, ui).await {
        return Some("its local model is not running".to_string());
    }
    let why = state.hub.factory.store.turn_refusal(agent_id)?;
    info!(%agent_id, %why, "Not starting the turn; the store refuses it");
    let shown = format!("This turn didn't start: {why}. Send it again later.");
    ui.send(UiCommand::ShowWarning(shown)).await;
    ui.send(UiCommand::Complete).await;
    Some(why)
}

/// Name the agent of `session` from `text` when it still needs a title.
fn spawn_title(
    state: &LoopState<'_>,
    session: &AgentSession,
    agent_loop: &AgentLoop,
    prompt: &Prompt,
) {
    let agent_id = session.agent_id();
    if state.hub.titles_turn(agent_id, prompt.mentions) {
        titles::spawn(
            Arc::clone(&state.hub),
            agent_id,
            aura_agent::KernelModelGateway::new(Arc::clone(&session.kernel)),
            agent_loop.config().clone(),
            titles::title_model(state.models.classifier_model()),
            prompt.text.clone(),
        );
    }
}

/// The task summarizing older history of `session`.
fn compact_task(
    state: &mut LoopState<'_>,
    session: &AgentSession,
    focus: Option<String>,
) -> Launch {
    let agent_id = session.agent_id();
    state.sync_turn_base();
    let (mut config, _) = state.hub.turn(
        session.definition.as_deref(),
        &session.kernel.agent_workspace(),
    );
    let models = state.dispatch_models(agent_id);
    models.limits().configure(&mut config, &models.turn_model());
    let row = Some(handlers::turn_summary(
        agent_id,
        "Summarizing older history",
        &config.model,
    ));
    Launch {
        task: Task::Compact {
            agent_loop: Box::new(AgentLoop::new(config)),
            focus,
        },
        steering: None,
        row,
    }
}

/// The turn that builds the plan at `path`, or `session`'s plan, once
/// [`plan_mode::start_build`] got it ready; `None` when it can't. `shown`
/// is whether the chat already shows what asked for it: a typed
/// "implement" is, so the long build prompt is not shown after it.
async fn build_work(
    state: &mut LoopState<'_>,
    session: &mut AgentSession,
    path: Option<String>,
    shown: bool,
) -> Option<Work> {
    let Some(text) = plan_mode::start_build(state, session, path).await else {
        super::factory::hooks::build_gave_up(state, session);
        return None;
    };
    Some(Work::Prompt {
        prompt: Prompt::build(text),
        shown,
    })
}

/// The agent loop and tools for a turn of `session`, the recorder of its
/// conversation's run when tracing is on, and how the turn leads when
/// its prompt asks for work a lead takes.
async fn prepare_turn(
    state: &mut LoopState<'_>,
    session: &mut AgentSession,
    models: &crate::model_selection::ModelSelection,
) -> (
    AgentLoop,
    Vec<ToolDefinition>,
    Option<Arc<RunRecorder>>,
    Option<subagents::LeadProfile>,
) {
    state.hub.send_definitions().await;
    state.sync_turn_base();
    let workspace = session.kernel.agent_workspace();
    let agent_id = session.agent_id();
    let (mut config, tools, lead) = state.hub.user_turn(session);
    models.limits().configure(&mut config, &models.turn_model());
    if !models.is_gate() {
        config.system_prompt.push_str("\n\n");
        config
            .system_prompt
            .push_str(&state.dispatch_context(agent_id, &config.model));
    }
    state.hub.send_instructions(agent_id, &workspace).await;
    state
        .hub
        .register_root(agent_id, &session.identity.name, workspace, &config);
    config.initial_todos.clone_from(&session.todos);
    state.hub.note_todos(agent_id, &session.todos);
    let memories = aura_engine::memory::push_memory_index(
        state.hub.factory.store.as_ref(),
        agent_id,
        &mut config.system_prompt,
    );
    config.memory_chars = memories.len();
    if let Some(ref mm) = state.memory_manager {
        mm.prepare_context(agent_id, &mut config.system_prompt)
            .await;
        config.observers.clear();
        config
            .observers
            .push(aura_engine::memory_observer::MemoryTurnObserver::new(
                Arc::clone(mm),
                session.agent_id(),
                None,
                Vec::new(),
                None,
            ));
    }
    let recorder = trace::recorder(state, session, &config.model);
    if let Some(rec) = &recorder {
        config.trace_blobs = rec.blob_store();
    }
    let notes = state.hub.notes.as_ref();
    let (agent_loop, tools) =
        crate::notes::fit_turn(notes, agent_id, AgentLoop::new(config), tools);
    (agent_loop, tools, recorder, lead)
}

/// When Gate routes the turn `agent_loop` is set up for (Gate is selected
/// and no permanent agent names its own model), what it routes among once
/// the prompt is classified. The turn shows Gate's choice when it makes
/// it, and leads as `lead` says when the prompt calls for a lead.
fn gate_turn(
    state: &LoopState<'_>,
    models: &crate::model_selection::ModelSelection,
    lead: Option<subagents::LeadProfile>,
) -> Option<GateTurn> {
    models.route()?;
    Some(GateTurn {
        candidates: models.gate_candidates(),
        limits: models.limits(),
        live: Arc::clone(&state.hub.gate),
        models: models.ui_command(),
        lead,
        hub: Arc::clone(&state.hub),
    })
}

/// How Gate records the prompt of a turn on `agent_loop`: the turn's model
/// is Gate's default when Gate is selected and the agent doesn't name its
/// own model (Gate's pick, or the local default when nothing else can
/// run), else pinned.
fn routing(models: &crate::model_selection::ModelSelection) -> Routing {
    Routing {
        classifier: models.classifier_model(),
        reason: if models.is_gate() {
            RouteReason::Default
        } else {
            RouteReason::Pinned
        },
    }
}

/// Re-probe Ollama when the selected model is local. Returns `true` after
/// telling `ui` why it can't run and ending its turn.
pub(super) async fn local_model_unavailable(state: &mut LoopState<'_>, ui: &AgentUi) -> bool {
    let choice = state.model_choice(ui.agent_id());
    if local_model_name(&state.models.for_choice(choice.as_deref()).turn_model()).is_none() {
        return false;
    }
    state.models.refresh_local().await;
    let _ = state.commands.send(state.models.ui_command()).await;
    let Some(hint) = state.models.for_choice(choice.as_deref()).local_hint() else {
        return false;
    };
    info!("Skipping local turn; model server is not ready");
    ui.send(handlers::system_message(hint)).await;
    ui.send(UiCommand::Complete).await;
    true
}
