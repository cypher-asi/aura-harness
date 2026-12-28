//! A coordinator's `cloud_replace`, `cloud_status` and `member_log` of a
//! machine, on the event loop's side
//! ([`crate::event_loop::coordinator_view::machines`]), and the user's
//! Replace machine, which `user_replace` confirms and hands here.
//!
//! A replace is `/cloud destroy` confirmed, then a member's start on a
//! fresh machine, in one step: the same [`destroy_reported`] and
//! [`place_reported`], so the member keeps its id, records, owed reports
//! and project. A coordinator's replace is posted to its channel; the
//! user's is said only in the agent's chat.
//!
//! ## Invariants
//!
//! - The loop checks what it owns first (placed, owner, busy, moving,
//!   starting, rate limit) and takes the member's [`MoveMark`]: no work
//!   of the member starts from then on, and a second ask is refused as
//!   moving.
//! - Nothing is destroyed before the machine was read for unsaved work
//!   ([`CloudHub::unsaved_work`]) and passed [`loss_gate`]; a refusal
//!   drops the mark and leaves the machine as it was.
//! - The fresh start is a member's start ([`Start::Member`]): a failure
//!   fails or holds the member as any failed member start does, when the
//!   loop hears the move ended.

use super::move_anyway::{destroy_reported, Destroying};
use super::placement::{place_reported, place_request, Placing};
use super::*;
use crate::cloud::hub::UnsavedWork;
use crate::event_loop::channels::post_note;
use crate::event_loop::coordinator_view::machines::desk::{
    loss_gate, replace_refusal, MachineAsk, ReplaceAnswer, ReplaceAsk, ReplaceFacts, Replacer,
};
use crate::event_loop::coordinator_view::machines::unsaved_json;
use crate::event_loop::handlers::system_message;
use std::time::Instant;
use tokio::sync::{mpsc, oneshot};

/// Longest the read of a machine's unsaved work may take.
const PROBE: Duration = Duration::from_secs(60);
/// The refusal when the cloud hub isn't up in this app.
const NO_CLOUD: &str = "the cloud isn't connected in this app";

/// Take up a coordinator's `ask` of a member's machine.
pub(in crate::event_loop) async fn handle_machine_ask(state: &mut LoopState<'_>, ask: MachineAsk) {
    match ask {
        MachineAsk::Replace(ask) => begin_replace(state, ask),
        MachineAsk::Status { member, reply } => begin_status(state, member, reply),
        MachineAsk::Log {
            member,
            lines,
            reply,
        } => begin_log(state, member, lines, reply),
    }
}

/// Read the end of `member`'s node log on a task of its own.
fn begin_log(
    state: &LoopState<'_>,
    member: AgentId,
    lines: usize,
    reply: oneshot::Sender<Result<String, String>>,
) {
    let Some(hub) = state.cloud.hub() else {
        let _ = reply.send(Err(NO_CLOUD.to_string()));
        return;
    };
    tokio::spawn(async move {
        let read = hub.node_log(member, lines, PROBE).await;
        let _ = reply.send(read.map(|log| format!("Node log of its machine, last lines:\n{log}")));
    });
}

/// Check what the loop owns for `ask`, then replace on a task of its own.
pub(super) fn begin_replace(state: &mut LoopState<'_>, ask: ReplaceAsk) {
    let member = ask.member;
    let Some(hub) = state.cloud.hub() else {
        let _ = ask.reply.send(ReplaceAnswer::refused(NO_CLOUD));
        return;
    };
    if let Some(why) = replace_refusal(&facts_of(state, &hub, member)) {
        let _ = ask.reply.send(ReplaceAnswer::refused(why));
        return;
    }
    let Some(request) = place_request(state, &hub, member, true) else {
        let why = "it has no project folder to run in the cloud";
        let _ = ask.reply.send(ReplaceAnswer::refused(why));
        return;
    };
    let mark = MoveMark::take(&state.cloud.shared, member);
    // As a move does: the machine, not the local kernel, writes for it.
    state.idle.remove(&member);
    state.hub.traces.close(member);
    let job = ReplaceJob {
        hub,
        agents: Arc::clone(&state.hub),
        commands: state.commands.clone(),
        shared: Arc::clone(&state.cloud.shared),
        request,
        workspace: lock(&state.hub.registry).project_folder(member),
        mark,
        ask,
    };
    tokio::spawn(job.run());
}

/// What the loop knows of `member` for a replace.
pub(super) fn facts_of(state: &LoopState<'_>, hub: &CloudHub, member: AgentId) -> ReplaceFacts {
    ReplaceFacts {
        placed: hub.is_placed(member),
        foreign_owner: foreign_owner(state, hub, member),
        busy: state.hub.is_working(member) || state.cloud.is_running(member),
        moving: state.cloud.is_moving(member),
        starting: state.hub.status.is_starting(member),
        wait: state
            .hub
            .coordinated
            .machines
            .may_replace(member, Instant::now())
            .err(),
    }
}

/// One replace, after the loop's checks.
pub(super) struct ReplaceJob {
    pub(super) hub: Arc<CloudHub>,
    pub(super) agents: Arc<AgentHub>,
    /// Where the member's chat and console go
    pub(super) commands: mpsc::Sender<UiCommand>,
    pub(super) shared: Arc<Shared>,
    /// The fresh machine's placement
    pub(super) request: PlaceRequest,
    /// The member's project folder here, its sandbox between machines
    pub(super) workspace: Option<PathBuf>,
    /// Held until the replace ended, whichever way
    pub(super) mark: MoveMark,
    pub(super) ask: ReplaceAsk,
}

impl ReplaceJob {
    /// Read the machine, refuse or answer that it started, then destroy
    /// it and place the member afresh. The mark goes last.
    pub(super) async fn run(self) {
        let Self {
            hub,
            agents,
            commands,
            shared,
            request,
            workspace,
            mark,
            ask,
        } = self;
        let Some(said) = approve(&hub, &agents, ask).await else {
            return;
        };
        let ui = AgentUi::new(commands.clone(), said.member);
        announce(&agents, &commands, &ui, &said).await;
        let destroying = Destroying {
            hub: Arc::clone(&hub),
            agent: said.member,
            ui: ui.clone(),
            shared: Arc::clone(&shared),
            workspace,
            end: crate::event_loop::checkpoints::machine_end(&agents, said.member),
        };
        let placing = Placing {
            hub,
            ui: ui.clone(),
            shared,
            start: Start::Member,
            cancel: None,
        };
        let (ok, note) = swap(&agents, ui, (destroying, placing), request, &said).await;
        let outcome = if ok { "done" } else { "failed" };
        let text = format!("{}'s machine replace {outcome}: {note}", said.member_name);
        said.post(&agents, &commands, text).await;
        drop(mark);
    }
}

/// What the rest of a started replace says, once it was approved.
struct Approved {
    member: AgentId,
    member_name: String,
    by: Replacer,
    reason: String,
    machine: String,
}

impl Approved {
    /// Post `text` to the coordinator's channel, by the coordinator and
    /// naming the member; nothing for the user's replace.
    async fn post(&self, agents: &AgentHub, commands: &mpsc::Sender<UiCommand>, text: String) {
        if let Replacer::Coordinator { id, channel_id, .. } = &self.by {
            post_note(agents, commands, channel_id, (*id, vec![self.member]), text).await;
        }
    }

    /// Why the machine is destroyed, as its console and log say.
    fn why(&self) -> String {
        match self.by {
            Replacer::Coordinator { .. } => {
                format!("replaced at a coordinator's word: {}", self.reason)
            }
            Replacer::User => "replaced at the user's word".to_string(),
        }
    }
}

/// Read what `ask`'s machine holds and answer it: refused when the loss
/// isn't accepted, else started (and counted for the rate limit).
async fn approve(hub: &CloudHub, agents: &AgentHub, ask: ReplaceAsk) -> Option<Approved> {
    let ReplaceAsk {
        member,
        member_name,
        by,
        reason,
        accept_loss,
        reply,
    } = ask;
    let unsaved = match saved_or_gated(hub, agents, member, accept_loss).await {
        Ok(unsaved) => unsaved,
        Err(refused) => {
            let _ = reply.send(*refused);
            return None;
        }
    };
    agents
        .coordinated
        .machines
        .note_replaced(member, Instant::now());
    let machine = unsaved.machine.clone();
    info!(%member, %machine, by = by.name(), %reason, "Replacing an agent's cloud machine");
    let _ = reply.send(ReplaceAnswer::Started {
        machine: machine.clone(),
        unsaved,
    });
    Some(Approved {
        member,
        member_name,
        by,
        reason,
        machine,
    })
}

/// What `member`'s machine holds, once a replace may destroy it: its work
/// checkpointed on the remote, else nothing to lose there, else the loss
/// accepted (R2.2).
///
/// # Errors
/// The refusal to answer with, naming the failed checkpoint.
async fn saved_or_gated(
    hub: &CloudHub,
    agents: &AgentHub,
    member: AgentId,
    accept_loss: bool,
) -> Result<UnsavedWork, Box<ReplaceAnswer>> {
    use crate::event_loop::checkpoints::{checkpoint_member, Transition, Why};
    let why = Why::Transition(Transition::Replace);
    let checkpoint = checkpoint_member(agents, member, why, true).await;
    let Some(unsaved) = hub.unsaved_work(member, PROBE).await else {
        let why = "it doesn't run on a cloud machine any more";
        return Err(Box::new(ReplaceAnswer::refused(why)));
    };
    if let Some(Ok(saved)) = &checkpoint {
        info!(member = %member.to_hex(), sha = %saved.sha, "A replace goes ahead: the member's work is checkpointed");
        return Ok(unsaved);
    }
    let head = match &checkpoint {
        Some(Err(failed)) => failed.head.as_deref(),
        _ => None,
    };
    if let Err(why) = loss_gate(&unsaved, accept_loss) {
        crate::event_loop::checkpoints::guard::log_refused(
            &member.to_hex(),
            Transition::Replace.as_str(),
            head,
            &unsaved.unpushed,
            unsaved.uncommitted.len(),
        );
        let failed = match &checkpoint {
            Some(Err(failed)) => format!(
                " Its checkpoint to the remote failed too ({}: {}).",
                failed.kind.as_str(),
                failed.message
            ),
            _ => String::new(),
        };
        return Err(Box::new(ReplaceAnswer::Refused {
            why: format!("{why}.{failed}"),
            unsaved: Some(unsaved),
        }));
    }
    if accept_loss && !unsaved.is_clean() {
        warn!(member = %member.to_hex(), head = head.unwrap_or("-"), unpushed = ?unsaved.unpushed, uncommitted = unsaved.uncommitted.len(), "accept_loss: a machine replace goes ahead with the member's work unsaved");
    }
    Ok(unsaved)
}

/// Say the replace in the member's chat and the channel, and put the
/// start on its row.
async fn announce(
    agents: &AgentHub,
    commands: &mpsc::Sender<UiCommand>,
    ui: &AgentUi,
    said: &Approved,
) {
    let line = format!("Machine replaced by {}: {}", said.by.name(), said.reason);
    ui.send(system_message(line.clone())).await;
    let text = format!(
        "{}: {line}. Machine {} goes; a fresh one starts.",
        said.member_name, said.machine
    );
    said.post(agents, commands, text).await;
    agents.status.begin_start(said.member);
    agents.send_agent_list().await;
}

/// Destroy the old machine and place the member on a fresh one, on one
/// console its row follows; whether it went, and what to say.
async fn swap(
    agents: &Arc<AgentHub>,
    ui: AgentUi,
    (destroying, placing): (Destroying, Placing),
    request: PlaceRequest,
    said: &Approved,
) -> (bool, String) {
    let member = destroying.agent;
    let console = BootConsoleUi::new(ui, BootKind::Replace)
        .tracking_start(Arc::clone(agents), member)
        .cause(said.by.cause());
    let why = said.why();
    let (ok, note) = console
        .report(
            async |boot| match destroy_reported(destroying, &why, &boot).await {
                Ok(saved) => {
                    let (ok, placed) = place_reported(placing, request, &boot).await;
                    (ok, format!("Old machine destroyed: {saved}. {placed}"))
                }
                Err(why) => (false, why),
            },
        )
        .await;
    console.end(ok, note.clone()).await;
    (ok, note)
}

/// Gather what the loop knows of `member`'s machine, then add what its
/// workspace inspection found, on a task of its own.
fn begin_status(
    state: &LoopState<'_>,
    member: AgentId,
    reply: oneshot::Sender<Result<serde_json::Value, String>>,
) {
    let Some(hub) = state.cloud.hub().filter(|hub| hub.is_placed(member)) else {
        let _ = reply.send(Ok(unplaced_status(state, member)));
        return;
    };
    let mut status = known_status(state, &hub, member);
    tokio::spawn(async move {
        let work = hub.unsaved_work(member, PROBE).await;
        add_inspection(&mut status, work.as_ref());
        let _ = reply.send(Ok(status));
    });
}

/// A lookup can succeed before a VM exists. Saved placements awaiting
/// reconnection are unknown, and a coordinator can work without its own VM.
fn unplaced_status(state: &LoopState<'_>, member: AgentId) -> serde_json::Value {
    let saved = state.cloud.placement_pending(member);
    let moving = state.cloud.is_moving(member);
    let starting = state.hub.status.is_starting(member);
    let queued = lock(&state.hub.cloud_starts).contains(&member);
    let manual = state.hub.recovery.manual_start_wait(member);
    let held = state.hub.recovery.is_held(member);
    let phase = if manual || (held && lock(&state.hub.cloud_members).contains(&member)) {
        "held"
    } else if saved {
        "disconnected"
    } else if moving || starting {
        "starting"
    } else if queued {
        "queued"
    } else if state.cloud.machine_root(member).is_some() {
        "shared"
    } else {
        "unplaced"
    };
    serde_json::json!({
        "state": phase,
        "placed": (!saved).then_some(false),
        "machine": null,
        "reachable": null,
        "claim_cached": false,
        "last_claim_build": null,
        "working": state.hub.is_working(member) || state.cloud.is_running(member),
        "moving": moving,
        "starting": starting,
        "held": held,
        "manual_retry": manual,
        "failure": state.hub.status.failure(member),
    })
}

/// The inspection may fail even though the node answered. Conversely, reading
/// via a provider shell says nothing about contact with the node.
fn add_inspection(status: &mut serde_json::Value, work: Option<&UnsavedWork>) {
    status["reachable"] = serde_json::json!(work.and_then(|work| work.reachable));
    if let Some(work) = work {
        status["unsaved"] = unsaved_json(work);
    }
}

/// What the loop knows of `member`'s machine without asking it.
fn known_status(state: &LoopState<'_>, hub: &CloudHub, member: AgentId) -> serde_json::Value {
    let hex = member.to_hex();
    let view = hub.fleet().view(&hex);
    let build = hub
        .fleet()
        .node_build(&hex)
        .filter(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()));
    let error = view.as_ref().and_then(|view| match &view.state {
        aura_engine_cloud::fleet::VmState::Error(why) => Some(why.clone()),
        _ => None,
    });
    let disk = hub.host_stats(member).map(|stats| {
        let free = stats.disk_total_bytes.saturating_sub(stats.disk_used_bytes);
        serde_json::json!({
            "free": format!("{} MiB", free >> 20),
            "free_bytes": free,
            "total_bytes": stats.disk_total_bytes,
            "sampled_ms": stats.sampled_ms,
        })
    });
    let replaced = state
        .hub
        .coordinated
        .machines
        .replaced_ago(member, Instant::now());
    serde_json::json!({
        "placed": true,
        "held": state.hub.recovery.is_held(member),
        "manual_retry": state.hub.recovery.manual_start_wait(member),
        "machine": view.as_ref().map(|view| view.machine.name.clone()),
        "state": view.as_ref().map(|view| view.state.label().to_string()),
        "claim_cached": hub.ready_placement_identity(member).is_some(),
        "last_claim_build": build,
        "error": error,
        "disk": disk,
        "working": state.hub.is_working(member) || state.cloud.is_running(member),
        "moving": state.cloud.is_moving(member),
        "starting": state.hub.status.is_starting(member),
        "failure": state.hub.status.failure(member),
        "low_disk": state.hub.status.low_disk(member),
        "replaced_minutes_ago": replaced.map(|ago| ago.as_secs() / 60),
    })
}

#[cfg(test)]
mod status_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn status_reachability_is_independent_of_inspection() {
        for (reachable, checked) in [(Some(true), false), (Some(false), false), (None, true)] {
            let work = UnsavedWork {
                reachable,
                checked,
                ..UnsavedWork::default()
            };
            let mut status = json!({});
            add_inspection(&mut status, Some(&work));
            assert_eq!(status.get("reachable"), Some(&json!(reachable)));
            assert_eq!(status["unsaved"]["checked"], checked);
        }
        let mut status = json!({});
        add_inspection(&mut status, None);
        assert_eq!(status.get("reachable"), Some(&json!(null)));
        assert!(status.get("unsaved").is_none());
    }
}
