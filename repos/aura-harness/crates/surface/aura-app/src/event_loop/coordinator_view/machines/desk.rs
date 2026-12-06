//! The coordinator's machine tools' way to the event loop, which owns
//! the cloud ([`MachineDesk`]), the rate limit on replaces, and the
//! checks a replace must pass, as pure functions.
//!
//! ## Invariants
//!
//! - A member's machine is replaced at most once per [`REPLACE_EVERY`],
//!   counted from the replace that started. The count lives in memory: a
//!   restart of the app clears it.
//! - Work that a replace would lose, or a machine that couldn't be read,
//!   refuses the replace unless the call accepts the loss
//!   ([`loss_gate`]).

use crate::cloud::hub::UnsavedWork;
use crate::event_loop::subagents::lock;
use aura_core_types::AgentId;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

/// Least time between two replaces of one member's machine.
pub(crate) const REPLACE_EVERY: Duration = Duration::from_secs(60 * 60);

/// What a coordinator asks of a member's machine.
#[derive(Debug)]
pub(crate) enum MachineAsk {
    /// Destroy it and place the member on a fresh one
    Replace(ReplaceAsk),
    /// Say how it is
    Status {
        /// The member
        member: AgentId,
        /// Where the status goes
        reply: oneshot::Sender<Result<serde_json::Value, String>>,
    },
    /// Read the end of its node log
    Log {
        /// The member
        member: AgentId,
        /// How many lines
        lines: usize,
        /// Where the lines go
        reply: oneshot::Sender<Result<String, String>>,
    },
}

/// Who asked for a replace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Replacer {
    /// A channel's coordinator, with `cloud_replace`: its id, its code or
    /// name, and the channel both it and the member are in, which hears
    /// how the replace went
    Coordinator {
        id: AgentId,
        name: String,
        channel_id: String,
    },
    /// The user, from the agent's menu or `/cloud replace`: only the
    /// agent's chat hears of it
    User,
}

impl Replacer {
    /// Who the agent's chat says replaced its machine.
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Coordinator { name, .. } => name,
            Self::User => "you",
        }
    }

    /// What the replace's console says caused it.
    pub(crate) const fn cause(&self) -> &'static str {
        match self {
            Self::Coordinator { .. } => "coordinator",
            Self::User => "user",
        }
    }
}

/// A replace, as the coordinator or the user asked it.
#[derive(Debug)]
pub(crate) struct ReplaceAsk {
    /// The member
    pub(crate) member: AgentId,
    /// Its code or name
    pub(crate) member_name: String,
    /// Who asked
    pub(crate) by: Replacer,
    /// Why, as the member's chat and the channel see it
    pub(crate) reason: String,
    /// Replace even when work would be lost, or can't be checked
    pub(crate) accept_loss: bool,
    /// Where the answer goes
    pub(crate) reply: oneshot::Sender<ReplaceAnswer>,
}

/// How a replace went, as far as the tool waits for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ReplaceAnswer {
    /// It is under way: the old machine goes, a fresh one starts
    Started {
        /// The machine destroyed
        machine: String,
        /// What it held, as read
        unsaved: UnsavedWork,
    },
    /// It was refused, and why; what the machine held when that was why
    Refused {
        /// Why
        why: String,
        /// What it held, as read, when the check ran
        unsaved: Option<UnsavedWork>,
    },
}

impl ReplaceAnswer {
    /// A refusal for `why`, before anything was read.
    pub(crate) fn refused(why: impl Into<String>) -> Self {
        Self::Refused {
            why: why.into(),
            unsaved: None,
        }
    }
}

/// Where the machine tools leave their asks, for the event loop, and
/// when each member's machine was last replaced.
pub(crate) struct MachineDesk {
    asks: mpsc::UnboundedSender<MachineAsk>,
    taken: Mutex<Option<mpsc::UnboundedReceiver<MachineAsk>>>,
    replaced: Mutex<HashMap<AgentId, Instant>>,
}

impl Default for MachineDesk {
    fn default() -> Self {
        let (asks, taken) = mpsc::unbounded_channel();
        Self {
            asks,
            taken: Mutex::new(Some(taken)),
            replaced: Mutex::default(),
        }
    }
}

impl MachineDesk {
    /// Leave `ask` for the event loop. `false` when no loop will read it.
    pub(crate) fn ask(&self, ask: MachineAsk) -> bool {
        self.asks.send(ask).is_ok()
    }

    /// The asks, for the event loop; `None` once taken.
    pub(crate) fn take_asks(&self) -> Option<mpsc::UnboundedReceiver<MachineAsk>> {
        lock(&self.taken).take()
    }

    /// Whether `member`'s machine may be replaced at `now`, else how long
    /// until it may.
    pub(crate) fn may_replace(&self, member: AgentId, now: Instant) -> Result<(), Duration> {
        let Some(last) = lock(&self.replaced).get(&member).copied() else {
            return Ok(());
        };
        let since = now.saturating_duration_since(last);
        match REPLACE_EVERY.checked_sub(since) {
            Some(wait) if !wait.is_zero() => Err(wait),
            _ => Ok(()),
        }
    }

    /// `member`'s machine replace started at `now`.
    pub(crate) fn note_replaced(&self, member: AgentId, now: Instant) {
        lock(&self.replaced).insert(member, now);
    }

    /// How long ago `member`'s machine was last replaced, if it was.
    pub(crate) fn replaced_ago(&self, member: AgentId, now: Instant) -> Option<Duration> {
        lock(&self.replaced)
            .get(&member)
            .map(|at| now.saturating_duration_since(*at))
    }
}

/// What the loop knows of a member when a replace is asked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ReplaceFacts {
    /// It runs on a cloud machine of its own
    pub(crate) placed: bool,
    /// Why another owner's machine isn't this app's to replace
    pub(crate) foreign_owner: Option<String>,
    /// A turn of it runs, here or on its machine
    pub(crate) busy: bool,
    /// It is moving between machines, or a replace of it is under way
    pub(crate) moving: bool,
    /// It is starting on a cloud machine
    pub(crate) starting: bool,
    /// How long until it may be replaced again
    pub(crate) wait: Option<Duration>,
}

/// Why a replace with `facts` must not start; `None` when it may.
pub(crate) fn replace_refusal(facts: &ReplaceFacts) -> Option<String> {
    if !facts.placed {
        return Some("it doesn't run on a cloud machine of its own".to_string());
    }
    if let Some(why) = &facts.foreign_owner {
        return Some(why.clone());
    }
    if facts.busy {
        return Some("it is working; wait until its turn ends".to_string());
    }
    if facts.moving {
        return Some("it is moving between machines, or being replaced already".to_string());
    }
    if facts.starting {
        return Some("it is starting on its machine; wait until the start ends".to_string());
    }
    facts.wait.map(|wait| {
        let minutes = wait.as_secs().div_ceil(60);
        format!("its machine was replaced less than an hour ago; try again in {minutes} min")
    })
}

/// Whether a replace may destroy a machine holding `work`: only when it
/// holds nothing that would be lost, or the loss is accepted.
///
/// # Errors
/// Why not, naming what would be lost or that it couldn't be read.
pub(crate) fn loss_gate(work: &UnsavedWork, accept_loss: bool) -> Result<(), String> {
    if accept_loss || work.is_clean() {
        return Ok(());
    }
    if !work.checked {
        let why = work.unchecked_why.as_deref().unwrap_or("it didn't answer");
        return Err(format!(
            "machine {} couldn't be checked for unsaved work ({why}); only what the hub \
             fetched at its last sleep is known. Ask the user, then call again with \
             `accept_loss: true` to replace it anyway",
            work.machine
        ));
    }
    Err(format!(
        "machine {} holds {} uncommitted file(s) and {} unpushed commit(s) a replace would \
         lose. Ask the user, then call again with `accept_loss: true` to replace it anyway",
        work.machine,
        work.uncommitted.len(),
        work.unpushed.len()
    ))
}
