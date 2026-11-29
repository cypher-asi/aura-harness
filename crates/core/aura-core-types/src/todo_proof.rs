//! What proves a todo done, beyond its agent marking it so.
//!
//! A todo counts as done only with evidence ([`TodoProof`]): a queue entry
//! for the code pushed for it landed on the target; the agent it was
//! assigned to reported it finished and the work needed no code; or the
//! agent whose list it is marked it completed in a turn that ended well
//! (a todo it did itself, such as a question it answered). Any other
//! finished todo is only closed: no longer tracked, not claimed done.

use serde::{Deserialize, Serialize};

/// Evidence that a todo was really done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum TodoProof {
    /// The agent it was assigned to reported it finished (`ok`), having
    /// pushed `pushed` (branch names) for it: done only when that is known
    /// to be nothing, else once one of them lands. `None` when what it
    /// pushed could not be read (the record of its pushes was lost, the
    /// assignment's message summarised away, or a subagent changed files):
    /// then it is never proved by the report alone.
    Reported {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pushed: Option<Vec<String>>,
    },
    /// A queue entry pushed for it landed; `merge` is its merge commit on
    /// the target.
    Landed { merge: String },
    /// The agent whose list it is marked it completed in a turn whose
    /// request ended well (not failed, not stopped): the turn was the work.
    Marked,
}

impl TodoProof {
    /// Whether it proves the todo done: a landing, or a report of work
    /// that pushed nothing.
    #[must_use]
    pub fn is_verified(&self) -> bool {
        match self {
            Self::Reported { pushed } => pushed.as_ref().is_some_and(Vec::is_empty),
            Self::Landed { .. } | Self::Marked => true,
        }
    }

    /// The proof once branch `branch` landed as `merge`: a report that
    /// pushed it becomes a landing; anything else stays as it is.
    #[must_use]
    pub fn landed(self, branch: &str, merge: &str) -> Self {
        match self {
            Self::Reported {
                pushed: Some(pushed),
            } if pushed.iter().any(|pushed| pushed == branch) => Self::Landed {
                merge: merge.to_string(),
            },
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_landing_or_a_report_without_code_is_verified() {
        assert!(TodoProof::Reported {
            pushed: Some(vec![])
        }
        .is_verified());
        assert!(TodoProof::Marked.is_verified());
        assert!(
            !TodoProof::Reported { pushed: None }.is_verified(),
            "unread"
        );
        let pushed = TodoProof::Reported {
            pushed: Some(vec!["aura/fix-rus1".into()]),
        };
        assert!(!pushed.is_verified());
        assert!(!pushed.clone().landed("aura/other", "abc").is_verified());
        let landed = pushed.landed("aura/fix-rus1", "abc");
        assert_eq!(
            landed,
            TodoProof::Landed {
                merge: "abc".into()
            }
        );
        assert!(landed.is_verified());
    }

    #[test]
    fn a_proof_round_trips_through_json() {
        for proof in [
            TodoProof::Reported {
                pushed: Some(vec![]),
            },
            TodoProof::Reported {
                pushed: Some(vec!["aura/a".into()]),
            },
            TodoProof::Reported { pushed: None },
            TodoProof::Landed {
                merge: "abc".into(),
            },
            TodoProof::Marked,
        ] {
            let json = serde_json::to_string(&proof).unwrap();
            assert_eq!(serde_json::from_str::<TodoProof>(&json).unwrap(), proof);
        }
        assert_eq!(
            serde_json::to_string(&TodoProof::Reported {
                pushed: Some(vec![])
            })
            .unwrap(),
            r#"{"kind":"reported","pushed":[]}"#
        );
        let old: TodoProof = serde_json::from_str(r#"{"kind":"reported"}"#).unwrap();
        assert!(
            !old.is_verified(),
            "a report that named no pushes proves nothing"
        );
    }
}
