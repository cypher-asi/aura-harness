//! The coordinator's `manage_members` way to the event loop, which owns
//! the agents, their queues and their holds ([`MemberDesk`]), and the
//! rate limit on retries.
//!
//! ## Invariants
//!
//! - A member is retried at most once per [`RETRY_EVERY`], counted from
//!   the retry that ran. The count lives in memory: a restart of the app
//!   clears it.

use crate::event_loop::subagents::lock;
use aura_core_types::AgentId;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

/// Least time between two retries of one member.
pub(crate) const RETRY_EVERY: Duration = Duration::from_secs(10 * 60);

/// What a coordinator does to members of its channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MemberAction {
    /// Move a finished one to the Archive
    Archive,
    /// Bring an archived one back
    Unarchive,
    /// Stop the turn it is on
    Stop,
    /// Let its hold go now
    Retry,
    /// Go on with zOS credits at a Claude plan's limit
    FallbackZos,
    /// Stop at a Claude plan's limit again
    FallbackOff,
    /// Request a move to this computer
    MoveLocal,
    /// Request a move to a cloud machine
    MoveCloud,
    /// Cancel the start of a member whose only work its coordinator took
    /// back (`assign` with `withdraw`): the app's own, never a call's
    #[serde(skip_deserializing)]
    CancelStart,
    /// Cancel the review of a member's plan-only work its coordinator
    /// took back (`assign` with `withdraw`): the app's own, never a call's
    #[serde(skip_deserializing)]
    CancelReview,
    /// Archive an agent the user asked to, once its members' work was
    /// checkpointed: the app's own, never a call's
    #[serde(skip_deserializing)]
    ArchiveChecked,
    /// Archive a member whose task is done, once Aura checked its work is
    /// on the remote (R4.3): the app's own, never a call's
    #[serde(skip_deserializing)]
    ArchiveFinished(u64),
}

impl MemberAction {
    /// Every action, as a call names it.
    pub(crate) const NAMES: [&'static str; 8] = [
        "archive",
        "unarchive",
        "stop",
        "retry",
        "fallback_zos",
        "fallback_off",
        "move_local",
        "move_cloud",
    ];

    /// What a call names it.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Archive => Self::NAMES[0],
            Self::Unarchive => Self::NAMES[1],
            Self::Stop => Self::NAMES[2],
            Self::Retry => Self::NAMES[3],
            Self::FallbackZos => Self::NAMES[4],
            Self::FallbackOff => Self::NAMES[5],
            Self::MoveLocal => Self::NAMES[6],
            Self::MoveCloud => Self::NAMES[7],
            Self::CancelStart => "cancel_start",
            Self::CancelReview => "cancel_review",
            Self::ArchiveChecked => "archive_checked",
            Self::ArchiveFinished(_) => "archive_finished",
        }
    }
}

/// A coordinator's `manage_members`, as the event loop gets it.
#[derive(Debug)]
pub(crate) struct MemberAsk {
    /// What to do
    pub(crate) action: MemberAction,
    /// The coordinator
    pub(crate) by: AgentId,
    /// The members
    pub(crate) members: Vec<AgentId>,
    /// Why, as each member's chat sees it
    pub(crate) reason: Option<String>,
    /// Where each member's outcome goes, in the order of `members`: what
    /// was done, or why it wasn't
    pub(crate) reply: oneshot::Sender<Vec<Result<String, String>>>,
}

/// Where `manage_members` leaves its asks, for the event loop, and when
/// each member was last retried.
pub(crate) struct MemberDesk {
    asks: mpsc::UnboundedSender<MemberAsk>,
    taken: Mutex<Option<mpsc::UnboundedReceiver<MemberAsk>>>,
    retried: Mutex<HashMap<AgentId, Instant>>,
}

impl Default for MemberDesk {
    fn default() -> Self {
        let (asks, taken) = mpsc::unbounded_channel();
        Self {
            asks,
            taken: Mutex::new(Some(taken)),
            retried: Mutex::default(),
        }
    }
}

impl MemberDesk {
    /// Leave `ask` for the event loop. `false` when no loop will read it.
    pub(crate) fn ask(&self, ask: MemberAsk) -> bool {
        self.asks.send(ask).is_ok()
    }

    /// The asks, for the event loop; `None` once taken.
    pub(crate) fn take_asks(&self) -> Option<mpsc::UnboundedReceiver<MemberAsk>> {
        lock(&self.taken).take()
    }

    /// Whether `member` may be retried at `now`, else how long until it
    /// may.
    pub(crate) fn may_retry(&self, member: AgentId, now: Instant) -> Result<(), Duration> {
        let Some(last) = lock(&self.retried).get(&member).copied() else {
            return Ok(());
        };
        match RETRY_EVERY.checked_sub(now.saturating_duration_since(last)) {
            Some(wait) if !wait.is_zero() => Err(wait),
            _ => Ok(()),
        }
    }

    /// `member` was retried at `now`.
    pub(crate) fn note_retried(&self, member: AgentId, now: Instant) {
        lock(&self.retried).insert(member, now);
    }

    /// Whether `member` was retried within the [`RETRY_EVERY`] before
    /// `now`: a hold now came back after that retry.
    pub(crate) fn retried_lately(&self, member: AgentId, now: Instant) -> bool {
        self.may_retry(member, now).is_err()
    }
}
