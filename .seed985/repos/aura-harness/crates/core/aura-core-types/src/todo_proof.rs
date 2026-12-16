//! What proves a todo done, beyond its agent marking it so.
//!
//! A todo counts as done only with evidence ([`TodoProof`]): the agent it
//! was assigned to reported it finished, having pushed code for it to the
//! merge queue ([`TodoProof::Shipped`]) or needing none; a queue entry
//! for that code landed; or the agent whose list it is marked it
//! completed in a turn that ended well (a todo it did itself, such as a
//! question it answered). Any other finished todo is only closed: no
//! longer tracked, not claimed done. The merge of shipped code is its own
//! work, the merge queue's: a real failure of it reopens the todo
//! ([`TodoProof::names`]).

use serde::{Deserialize, Serialize};

/// Evidence that a todo was really done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum TodoProof {
    /// The agent it was assigned to reported it finished (`ok`), having
    /// pushed `pushed` (branch names) for it. Done when that is known to
    /// be nothing; a report naming branches is written as
    /// [`TodoProof::Shipped`] now, and an old one naming some reads as
    /// that. `None` when what it pushed could not be read (the record of
    /// its pushes was lost, the assignment's message summarised away, or
    /// a subagent changed files): then it is never proved by the report
    /// alone.
    Reported {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pushed: Option<Vec<String>>,
    },
    /// The agent it was assigned to reported it finished and pushed
    /// `branches` for it to the merge queue: done, the merge left to the
    /// queue.
    Shipped { branches: Vec<String> },
    /// A queue entry pushed for it landed; `merge` is its merge commit on
    /// the target.
    Landed { merge: String },
    /// The agent whose list it is marked it completed in a turn whose
    /// request ended well (not failed, not stopped): the turn was the work.
    Marked,
}

impl TodoProof {
    /// The proof of a finished report that pushed `pushed`: shipped when
    /// it names branches.
    #[must_use]
    pub fn reported(pushed: Option<Vec<String>>) -> Self {
        match pushed {
            Some(branches) if !branches.is_empty() => Self::Shipped { branches },
            pushed => Self::Reported { pushed },
        }
    }

    /// Whether it proves the todo done: a report whose pushes are known,
    /// a landing, or a turn that did it.
    #[must_use]
    pub fn is_verified(&self) -> bool {
        match self {
            Self::Reported { pushed } => pushed.is_some(),
            Self::Shipped { .. } | Self::Landed { .. } | Self::Marked => true,
        }
    }

    /// The branches it was shipped with, awaiting their merge: none once
    /// one landed.
    #[must_use]
    pub fn shipped(&self) -> &[String] {
        match self {
            Self::Shipped { branches }
            | Self::Reported {
                pushed: Some(branches),
            } => branches,
            Self::Reported { pushed: None } | Self::Landed { .. } | Self::Marked => &[],
        }
    }

    /// Whether it was shipped with branch `branch`, not yet landed.
    #[must_use]
    pub fn names(&self, branch: &str) -> bool {
        self.shipped().iter().any(|shipped| shipped == branch)
    }

    /// The proof once branch `branch` landed as `merge`: one shipped with
    /// it becomes a landing; anything else stays as it is.
    #[must_use]
    pub fn landed(self, branch: &str, merge: &str) -> Self {
        if self.names(branch) {
            Self::Landed {
                merge: merge.to_string(),
            }
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests;
