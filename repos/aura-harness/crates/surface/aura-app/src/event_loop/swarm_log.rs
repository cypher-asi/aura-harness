//! What the event loop writes to the swarm journal
//! ([`crate::app_log::swarm`]): each agent's turns and the notices and
//! inbox messages it delivers, and once a minute a `heartbeat` of every
//! channel member, the merge queues ([`super::factory::service`]) and the
//! loop itself. The freeze watchdog ([`crate::app_log::watchdog`]) starts
//! with it.

use super::channels::{code_or_name, is_coordinator, state_word};
use super::notices::Notice;
use super::subagents::{lock, AgentHub};
use super::turns::{Prompt, Request};
use crate::app_log::{stderr, swarm};
use aura_core_types::AgentId;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// How often the heartbeat is written.
const HEARTBEAT: Duration = Duration::from_secs(60);

/// Start the freeze watchdog, and the heartbeat until `quit`.
pub(super) fn start(hub: &Arc<AgentHub>, quit: CancellationToken) {
    crate::app_log::watchdog::start();
    let hub = Arc::clone(hub);
    tokio::spawn(async move {
        loop {
            tokio::select! {
                () = quit.cancelled() => return,
                () = tokio::time::sleep(HEARTBEAT) => {}
            }
            let queues = super::factory::service::queues_now().await;
            swarm::record("heartbeat", heartbeat(&hub, &queues));
        }
    });
}

/// `agent`'s id as `aura.log` shortens it: its first 16 hex digits.
pub(super) fn short(agent: AgentId) -> String {
    let hex = agent.to_hex();
    hex[..hex.len().min(16)].to_string()
}

/// Who `agent` is: its id, code or name, and whether it coordinates.
fn who(hub: &AgentHub, agent: AgentId) -> Value {
    let registry = lock(&hub.registry);
    let coordinator = registry
        .find(agent)
        .is_some_and(|found| is_coordinator(found.definition.as_deref()));
    json!({
        "agent": short(agent),
        "name": code_or_name(&registry, agent),
        "coordinator": coordinator,
    })
}

/// What started a turn on `prompt`.
fn cause(prompt: &Prompt) -> &'static str {
    match prompt.request {
        _ if prompt.mentions => "user",
        Request::Build => "build",
        Request::Resume => "message",
        Request::New => "task",
    }
}

/// `agent` started a turn on `prompt`, here or (`cloud`) on its machine.
pub(super) fn turn_started(hub: &AgentHub, agent: AgentId, prompt: &Prompt, cloud: bool) {
    let mut fields = who(hub, agent);
    fields["cloud"] = json!(cloud);
    fields["cause"] = json!(cause(prompt));
    fields["urgent"] = json!(prompt.urgent);
    fields["topic"] = json!(prompt.topic);
    fields["owes"] = json!(hub.inbox.owed_by(agent));
    fields["text"] = json!(swarm::text(&prompt.text));
    swarm::turn_started(&short(agent), fields);
}

/// The [`turn_ended`] outcome of a turn that `failed`, was stopped by the
/// user to carry on (`interrupted`) or otherwise `cancelled`.
pub(super) const fn outcome(failed: bool, interrupted: bool, cancelled: bool) -> &'static str {
    if failed {
        "failed"
    } else if interrupted {
        "interrupted"
    } else if cancelled {
        "cancelled"
    } else {
        "done"
    }
}

/// `agent`'s cloud turn ended, failing because of `failure` if at all
/// ([`super::cloud`]'s stop word when it was stopped); `interrupted` when
/// the user stopped it to carry on.
pub(super) fn cloud_turn_ended(
    hub: &AgentHub,
    agent: AgentId,
    failure: Option<&str>,
    interrupted: bool,
) {
    let stopped = failure == Some(super::cloud::STOPPED);
    let failed = failure.is_some() && !stopped;
    turn_ended(hub, agent, outcome(failed, interrupted, stopped), failure);
}

/// `agent`'s turn ended: `done`, `failed`, `cancelled`, `interrupted`,
/// `held` for a retry, or `lost` with no outcome, because of `why`.
pub(super) fn turn_ended(hub: &AgentHub, agent: AgentId, outcome: &str, why: Option<&str>) {
    let mut fields = who(hub, agent);
    fields["outcome"] = json!(outcome);
    fields["why"] = json!(why.map(swarm::text));
    fields["owes"] = json!(hub.inbox.owed_by(agent));
    fields["queued"] = json!(hub.standing.queued(agent).unwrap_or(0));
    swarm::turn_ended(&short(agent), fields);
}

/// The loop delivers `notice` to its agent: an `inbox` record for a
/// message from another agent, else a `notice` record.
pub(super) fn notice(hub: &AgentHub, notice: &Notice) {
    let mut fields = who(hub, notice.to);
    let event = match notice.inbox {
        Some(kind) => {
            fields["kind"] = json!(format!("{kind:?}").to_lowercase());
            "inbox"
        }
        None => "notice",
    };
    fields["starts_turn"] = json!(!notice.prompt.is_empty());
    fields["urgent"] = json!(notice.urgent);
    fields["topic"] = json!(notice.topic);
    let said = if notice.shown.is_empty() {
        &notice.prompt
    } else {
        &notice.shown
    };
    fields["text"] = json!(swarm::text(said));
    swarm::record(event, fields);
}

fn heartbeat(hub: &AgentHub, queues: &[Value]) -> Value {
    let agents = roster(hub);
    let mut states: BTreeMap<&str, usize> = BTreeMap::new();
    for agent in &agents {
        *states
            .entry(agent["state"].as_str().unwrap_or("free"))
            .or_default() += 1;
    }
    let states = json!(states);
    let window = swarm::take_loop_window();
    let (in_flight, last_end) = swarm::loop_state();
    let (threads, rss_mb) = process_now();
    json!({
        "states": states,
        "agents": agents,
        "queues": queues,
        "loop": {
            "events": window.events,
            "busy_ms": ms(window.busy),
            "slowest": window.slowest.map(|(kind, took)| json!({"kind": kind, "ms": ms(took)})),
            "in_flight": in_flight.map(|(kind, took)| json!({"kind": kind, "s": took.as_secs()})),
            "idle_s": last_end.map(|ago| ago.as_secs()),
        },
        "process": {
            "threads": threads,
            "rss_mb": rss_mb,
            "stderr_dropped": stderr::dropped(),
        },
    })
}

/// Every channel member not archived, coordinators first: what keeps it
/// from being free, what it was last on, what waits for it and what it
/// owes.
fn roster(hub: &AgentHub) -> Vec<Value> {
    let members: Vec<AgentId> = lock(&hub.channel_members).iter().copied().collect();
    let mut live: Vec<(AgentId, Value, Option<String>)> = {
        let registry = lock(&hub.registry);
        members
            .into_iter()
            .filter_map(|agent| {
                let found = registry.find(agent)?;
                let shown = json!({
                    "agent": short(agent),
                    "name": code_or_name(&registry, agent),
                    "coordinator": is_coordinator(found.definition.as_deref()),
                });
                (!found.archived && !found.removed).then(|| (agent, shown, found.title.clone()))
            })
            .collect()
    };
    live.sort_by_key(|(_, shown, _)| {
        let name = shown["name"].as_str().unwrap_or_default().to_string();
        (!shown["coordinator"].as_bool().unwrap_or(false), name)
    });
    live.into_iter()
        .map(|(agent, mut shown, title)| {
            shown["state"] = json!(state_word(hub, agent).unwrap_or("free"));
            shown["title"] = json!(title.as_deref().map(swarm::text));
            shown["queued"] = json!(hub.standing.queued(agent).unwrap_or(0));
            shown["owes"] = json!(hub.inbox.owed_by(agent));
            shown["parked"] = json!(hub.inbox.is_parked(agent));
            shown["turn_s"] = json!(swarm::turn_running(&short(agent)).map(|ran| ran.as_secs()));
            shown
        })
        .collect()
}

fn ms(took: Duration) -> u64 {
    u64::try_from(took.as_millis()).unwrap_or(u64::MAX)
}

/// This process's threads and resident memory in MiB, where `/proc`
/// says.
fn process_now() -> (Option<u64>, Option<u64>) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |name: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name))?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()
    };
    (field("Threads:"), field("VmRSS:").map(|kib| kib / 1024))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_outranks_a_stop_and_an_interrupt_outranks_a_cancel() {
        assert_eq!(outcome(true, true, true), "failed");
        assert_eq!(outcome(false, true, true), "interrupted");
        assert_eq!(outcome(false, false, true), "cancelled");
        assert_eq!(outcome(false, false, false), "done");
    }

    #[test]
    fn a_turn_says_what_started_it() {
        let typed = Prompt::typed("fix it".to_string(), Vec::new());
        assert_eq!(cause(&typed), "user");
        assert_eq!(cause(&Prompt::build("go".to_string())), "build");
        assert_eq!(cause(&Prompt::notice("done".to_string())), "message");
        let assigned = Prompt::inbox("task".to_string(), Request::New);
        assert_eq!(cause(&assigned), "task");
    }

    #[test]
    fn an_agent_is_named_by_its_first_sixteen_hex_digits() {
        let agent = AgentId::generate();
        assert_eq!(short(agent), agent.to_hex()[..16]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_process_reports_its_threads_and_memory() {
        let (threads, rss_mb) = process_now();
        assert!(threads.is_some_and(|n| n >= 1));
        assert!(rss_mb.is_some());
    }
}
