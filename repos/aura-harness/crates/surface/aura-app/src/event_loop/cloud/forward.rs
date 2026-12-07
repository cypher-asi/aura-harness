//! A cloud turn's stream in its agent's chat, and the chat title the turn
//! gives it. A stream that shows only how the turn ends (one attached to
//! again, or a turn followed after Aura restarted) has the chat rebuilt
//! from the record as the hub copies it.

use super::call_usage::counts_model_call;
use super::tool_view::{failure_hint, show_tool};
pub(super) use super::turn_marks::WaitingMark;
use super::turn_marks::{console_kind, follows_todos, shows_plan_fallback, wakes};
use super::*;

/// Applies a cloud chat's title.
pub(super) type TitleSink = Box<dyn Fn(String) -> BoxFuture<'static, ()> + Send + Sync>;

/// Titles `agent` in the agents list and, when that took, on its placement,
/// which names it in mail.
pub(super) fn title_sink(agents: Arc<AgentHub>, hub: Arc<CloudHub>, agent: AgentId) -> TitleSink {
    Box::new(move |title| {
        let agents = Arc::clone(&agents);
        let hub = Arc::clone(&hub);
        Box::pin(async move {
            if agents.apply_title(agent, &title).await {
                hub.rename(agent, &title);
            }
        })
    })
}

/// Where a cloud chat's title goes, with the title made from its prompt
/// for when the machine sends none.
pub(super) struct Titles {
    sink: TitleSink,
    fallback: Option<String>,
}

impl Titles {
    pub(super) fn new(sink: TitleSink, prompt: &str) -> Self {
        Self {
            sink,
            fallback: Some(aura_agent::titles::fallback_title(prompt)),
        }
    }

    async fn apply(&mut self, title: String) {
        self.fallback = None;
        (self.sink)(title).await;
    }

    /// Apply the title made from the prompt, unless one was applied.
    pub(super) async fn finish(&mut self) {
        if let Some(title) = self.fallback.take() {
            (self.sink)(title).await;
        }
    }
}

/// Shows a cloud chat as its copied record has it now: when the record
/// grew past the chat last shown, or, forced, whatever was shown since.
pub(super) type ChatReload = Box<dyn Fn(bool) -> BoxFuture<'static, ()> + Send + Sync>;

/// Shows `agent`'s chat in `ui` as its record has it: when the record
/// grew past the chat last shown, or always when `force` is passed.
pub(super) fn chat_reload(agents: Arc<AgentHub>, ui: AgentUi, agent: AgentId) -> ChatReload {
    Box::new(move |force| {
        let agents = Arc::clone(&agents);
        let ui = ui.clone();
        Box::pin(async move {
            let read = move || {
                if force {
                    crate::event_loop::agents::current_chat(&agents, agent)
                } else {
                    crate::event_loop::agents::newer_chat(&agents, agent)
                }
            };
            if let Some(chat) = tokio::task::spawn_blocking(read).await.ok().flatten() {
                ui.send(UiCommand::LoadConversation(chat)).await;
            }
        })
    })
}

/// What a cloud turn shows outside its chat's stream.
#[derive(Default)]
pub(super) struct TurnExtras {
    /// Where the chat's title goes; `None` when it needs none.
    pub(super) titles: Option<Titles>,
    /// The context window of the model the turn asked for.
    pub(super) context_limit: Option<u64>,
    /// Shows the chat from the record, once the turn's stream shows only
    /// how it ends ([`RemoteEvent::Copied`]).
    pub(super) reload: Option<ChatReload>,
    /// Whether the chat shows the turn from its record: a turn attached
    /// to again, or followed after Aura restarted, streams no reply.
    pub(super) from_record: bool,
    /// Where the turn notes, for the agent's rows and its peers, that it
    /// waits for the one already under way on its machine
    pub(super) waiting: Option<WaitingMark>,
    /// Set on a turn an earlier run of Aura asked for: when it turns out
    /// cut short, its agent carries on instead of giving up what it owes
    pub(super) cut_short: Option<CutShort>,
    /// The reply text the turn streamed since its last tool call: its
    /// last words once it ends, which answer what it was asked
    pub(super) said: String,
    /// Why the turn's conversation could not be copied here, once the
    /// hub says so ([`RemoteEvent::CopyFailed`])
    pub(super) copy_failed: Option<String>,
}

/// How an agent whose followed turn was cut short carries on: the
/// harness notice it is sent, which starts its next turn once the loop
/// frees it. What it owes stays owed.
pub(super) struct CutShort {
    pub(super) notices: crate::event_loop::notices::NoticeSender,
    pub(super) agent: AgentId,
    /// The prompt asking it to carry on
    pub(super) resume: String,
}

/// What the chat says as an agent cut short carries on.
const CARRIES_ON: &str = "↻ Carrying on after the app restarted";

impl CutShort {
    /// Ask the agent to carry on.
    pub(super) fn carry_on(&self) {
        let notice = crate::event_loop::notices::Notice {
            to: self.agent,
            shown: CARRIES_ON.to_string(),
            prompt: self.resume.clone(),
            inbox: None,
            topic: None,
            urgent: false,
        };
        if self.notices.send(notice).is_err() {
            tracing::warn!(agent = %self.agent, "The terminal is shutting down; the agent is not asked to carry on");
        }
    }
}

impl TurnExtras {
    /// Show the chat from the record from now on, as it has it now.
    pub(super) async fn show_record(&mut self) {
        self.from_record = true;
        if let Some(reload) = &self.reload {
            reload(false).await;
        }
    }

    /// The turn's stream caught up on what its machine did and goes live
    /// ([`RemoteEvent::CaughtUp`]): show the chat as the record has it,
    /// whether or not it grew, so what the stream showed before it
    /// dropped is replaced; the stream's events add to it from here. The
    /// chat is rebuilt from the record once more when the turn ends.
    pub(super) async fn catch_up(&mut self) {
        self.from_record = true;
        if let Some(reload) = &self.reload {
            reload(true).await;
        }
    }
}

/// [`forward`] a turn of `agent` from `rx` to `ui`, noting in `hub` while
/// it waits on its machine, as a cloud turn does: for tests outside this
/// module.
#[cfg(test)]
pub(in crate::event_loop) async fn forward_marking_waits(
    hub: Arc<AgentHub>,
    agent: AgentId,
    ui: &AgentUi,
    rx: &mut tokio::sync::mpsc::Receiver<RemoteEvent>,
) {
    let mut extras = TurnExtras {
        waiting: Some(WaitingMark { hub, agent }),
        ..TurnExtras::default()
    };
    forward(ui, rx, &mut extras, &CancellationToken::new()).await;
}

/// [`forward`] a turn followed after Aura restarted from `rx` to `ui`, its
/// chat shown from the record as a followed turn's is: for tests outside
/// the event loop.
#[cfg(test)]
pub(crate) async fn forward_followed(
    ui: &AgentUi,
    rx: &mut tokio::sync::mpsc::Receiver<RemoteEvent>,
) {
    let mut extras = TurnExtras {
        from_record: true,
        ..TurnExtras::default()
    };
    forward(ui, rx, &mut extras, &CancellationToken::new()).await;
}

/// How a cloud turn's stream ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TurnEnd {
    /// The reply ended.
    Done,
    /// The turn failed, or its stream closed first, and why.
    Failed(String),
}

/// Why a turn whose stream closed before the reply ended stopped.
pub(super) const CLOSED_EARLY: &str = "its machine stopped answering before the turn ended";

impl TurnEnd {
    /// The PROCESSES status of a turn that ended so, when the user
    /// `stopped` it or not.
    pub(super) const fn status(&self, _requested: bool) -> ProcessStatus {
        // A cancelled watcher is not an acknowledgement from the node.
        match self {
            Self::Done => ProcessStatus::Exited,
            Self::Failed(_) => ProcessStatus::Failed,
        }
    }
}

/// Show a cloud turn's events in its agent's chat, which works on the
/// turn until it ends. A turn ended by `cancel` says so, without an error.
pub(super) async fn forward(
    ui: &AgentUi,
    rx: &mut tokio::sync::mpsc::Receiver<RemoteEvent>,
    extras: &mut TurnExtras,
    cancel: &CancellationToken,
) -> TurnEnd {
    // A prompt typed into the chat put it to work already; one from the
    // channel or the queue did not, and an idle chat folds each group of
    // steps as soon as none of them runs.
    ui.send(UiCommand::TurnStarted { prompt: None }).await;
    let rows = extras
        .waiting
        .as_ref()
        .map(|mark| (Arc::clone(&mark.hub), mark.agent));
    let mut chat = TurnChat::new(ui, cancel, rows);
    let mut end = TurnEnd::Failed(CLOSED_EARLY.to_string());
    while let Some(event) = rx.recv().await {
        if let RemoteEvent::Boot(event) = event {
            chat.show_boot(event).await;
            continue;
        }
        // Arrives mid-reply; the reply streams on around it.
        if let RemoteEvent::Title(title) = event {
            if let Some(titles) = extras.titles.as_mut() {
                titles.apply(title).await;
            }
            continue;
        }
        if shows_plan_fallback(ui, extras, &event).await
            || follows_todos(ui, extras, &event).await
            || counts_model_call(ui, extras, &event).await
        {
            continue;
        }
        if let Some(mark) = &extras.waiting {
            mark.see(&event).await;
        }
        // A record copied as a turn reattaches is part of reattaching.
        if !matches!(event, RemoteEvent::Copied) {
            chat.end_wake(&event).await;
        }
        chat.close_open(&event).await;
        if takes_record_event(extras, &event).await {
            continue;
        }
        note_said(&mut extras.said, &event);
        if let Some(ended) = chat.show(event, extras.context_limit).await {
            end = ended;
            break;
        }
    }
    if let Some(mark) = &extras.waiting {
        mark.set(false).await;
    }
    chat.finish(extras).await;
    end
}

/// Take `event` when it tells of the turn's record rather than its
/// stream; returns whether it did.
async fn takes_record_event(extras: &mut TurnExtras, event: &RemoteEvent) -> bool {
    match event {
        // A failed turn's copy is tried before its failure is sent.
        RemoteEvent::CopyFailed(why) => extras.copy_failed = Some(why.clone()),
        RemoteEvent::Copied => extras.show_record().await,
        RemoteEvent::CaughtUp => extras.catch_up().await,
        _ => return false,
    }
    true
}

/// Keep in `said` the reply text `event` adds: a tool call starts the
/// turn's words afresh, so what is left at its end is its last message.
fn note_said(said: &mut String, event: &RemoteEvent) {
    match event {
        RemoteEvent::Text(text) => said.push_str(text),
        RemoteEvent::ToolStart { .. } => said.clear(),
        _ => {}
    }
}

/// What a cloud turn has open in its chat.
struct TurnChat<'a> {
    ui: &'a AgentUi,
    cancel: &'a CancellationToken,
    streaming: bool,
    thinking: bool,
    /// A sleeping machine's wake, or a reconnect to a running one, shown
    /// until the turn's first event.
    waking: Option<BootConsoleUi>,
    /// Whether that console is a reconnect rather than a wake.
    reconnect: bool,
    /// The agent whose rows follow the console's steps
    rows: Option<(Arc<AgentHub>, AgentId)>,
}

impl<'a> TurnChat<'a> {
    /// A turn's chat in `ui`, ended by `cancel`, whose consoles' steps
    /// show on the `rows` of its agent.
    fn new(
        ui: &'a AgentUi,
        cancel: &'a CancellationToken,
        rows: Option<(Arc<AgentHub>, AgentId)>,
    ) -> Self {
        Self {
            ui,
            cancel,
            streaming: false,
            thinking: false,
            waking: None,
            reconnect: false,
            rows,
        }
    }

    /// Show a boot step of the machine in a console, which says
    /// "Waking cloud machine" when the steps begin with a wake and
    /// "Reconnecting…" when the machine is already up and only its node
    /// is claimed again (a turn picked up after a restart).
    async fn show_boot(&mut self, event: BootEvent) {
        if self.waking.is_none() {
            self.reconnect = !wakes(&event);
            let (kind, row_title) = console_kind(&event);
            let console = BootConsoleUi::new(self.ui.clone(), kind).cause("turn");
            self.waking = Some(match &self.rows {
                Some((hub, agent)) => console.tracking_steps(Arc::clone(hub), *agent, row_title),
                None => console,
            });
        }
        if let Some(console) = &self.waking {
            console.show(vec![event]).await;
        }
    }

    /// The turn's first event ends the wake's console.
    async fn end_wake(&mut self, event: &RemoteEvent) {
        let Some(console) = self.waking.take() else {
            return;
        };
        match event {
            RemoteEvent::Failed(_) if self.cancel.is_cancelled() => {
                console
                    .end(false, "Stop requested; its machine has not confirmed the stop.".to_string())
                    .await;
            }
            RemoteEvent::Failed(err) if self.reconnect => {
                console
                    .end(false, format!("Could not reconnect to the machine: {err}"))
                    .await;
            }
            RemoteEvent::Failed(err) => {
                console
                    .end(false, format!("Could not wake the machine: {err}"))
                    .await;
            }
            RemoteEvent::Status(status) if status == crate::cloud::hub::WAITING => {
                console.end(true, "Machine is awake.".to_string()).await;
            }
            _ if self.reconnect => {
                console
                    .end(true, "Reconnected; its turn runs on.".to_string())
                    .await;
            }
            _ => {
                console
                    .end(true, "Awake; the turn runs on it.".to_string())
                    .await;
            }
        }
    }

    /// Close the thinking or streaming block `event` does not continue.
    async fn close_open(&mut self, event: &RemoteEvent) {
        if self.thinking && !matches!(event, RemoteEvent::Thinking(_)) {
            self.ui.send(UiCommand::FinishThinking).await;
            self.thinking = false;
        }
        if self.streaming && !matches!(event, RemoteEvent::Text(_)) {
            self.ui.send(UiCommand::FinishStreaming).await;
            self.streaming = false;
        }
    }

    /// Show `event`. Returns how the turn ended, once it has.
    async fn show(&mut self, event: RemoteEvent, context_limit: Option<u64>) -> Option<TurnEnd> {
        let ui = self.ui;
        match event {
            RemoteEvent::Status(status) => ui.send(UiCommand::SetStatus(status)).await,
            RemoteEvent::Warning(message) => ui.send(UiCommand::ShowWarning(message)).await,
            RemoteEvent::Boot(_)
            | RemoteEvent::Title(_)
            | RemoteEvent::Copied
            | RemoteEvent::CaughtUp
            | RemoteEvent::PlanFallback(_)
            | RemoteEvent::Todos(_)
            | RemoteEvent::CopyFailed(_) => {}
            // `close_open` ended the reply the call wrote; its usage was
            // counted before it was shown.
            RemoteEvent::ModelCallEnd | RemoteEvent::ModelCall(_) => {}
            RemoteEvent::Text(text) => self.append_text(text).await,
            RemoteEvent::Thinking(text) => self.append_thinking(text).await,
            event @ (RemoteEvent::ToolStart { .. }
            | RemoteEvent::ToolInput { .. }
            | RemoteEvent::ToolOutput { .. }
            | RemoteEvent::ToolResult { .. }) => show_tool(ui, event).await,
            // One that ended while no app watched comes without usage.
            RemoteEvent::Done(usage) if *usage == aura_core_protocol::SessionUsage::default() => {
                return Some(TurnEnd::Done);
            }
            RemoteEvent::Done(usage) => {
                let limit = context_limit.or_else(|| {
                    (!usage.model.is_empty())
                        .then(|| aura_engine::context_window_for_model(&usage.model))
                });
                ui.send(UiCommand::SetContext(
                    crate::event_loop::hud::remote_context_view(&usage, limit),
                ))
                .await;
                return Some(TurnEnd::Done);
            }
            RemoteEvent::Failed(err) if self.cancel.is_cancelled() => {
                info!(error = %err, "Cancelled cloud turn ended with an error");
                ui.send(UiCommand::ShowWarning("Stop requested; its machine has not confirmed the stop.".to_string()))
                    .await;
                return Some(TurnEnd::Failed(err));
            }
            RemoteEvent::Failed(err) => {
                ui.send(UiCommand::ShowError(format!(
                    "cloud turn failed: {err}{}",
                    failure_hint(&err)
                )))
                .await;
                return Some(TurnEnd::Failed(err));
            }
        }
        None
    }

    async fn append_text(&mut self, text: String) {
        if !self.streaming {
            self.ui.send(UiCommand::StartStreaming).await;
            self.streaming = true;
        }
        self.ui.send(UiCommand::AppendText(text)).await;
    }

    async fn append_thinking(&mut self, text: String) {
        if !self.thinking {
            self.ui.send(UiCommand::StartThinking).await;
            self.thinking = true;
        }
        self.ui.send(UiCommand::AppendThinking(text)).await;
    }

    /// Close what the turn left open, title the chat if the machine did
    /// not, and complete the chat.
    async fn finish(self, extras: &mut TurnExtras) {
        if let Some(console) = self.waking {
            let said = if self.reconnect {
                "The turn ended while Aura reconnected to it."
            } else {
                "The turn ended while the machine woke."
            };
            console.end(false, said.to_string()).await;
        }
        if let Some(titles) = extras.titles.as_mut() {
            titles.finish().await;
        }
        if self.thinking {
            self.ui.send(UiCommand::FinishThinking).await;
        }
        if self.streaming {
            self.ui.send(UiCommand::FinishStreaming).await;
        }
        // Status text alone leaves the chat in Processing, where `forward`
        // put it, so the working line would keep saying Thinking after the
        // turn is over.
        self.ui.send(UiCommand::Complete).await;
    }
}
