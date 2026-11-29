//! Identifiers of workflows and what is in them.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Longest id, in bytes.
pub const MAX_ID_LEN: usize = 128;

/// Why a string is no id.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdError {
    /// Empty, or only whitespace.
    #[error("{kind} id is empty")]
    Empty {
        /// Which id
        kind: &'static str,
    },
    /// Longer than [`MAX_ID_LEN`] bytes.
    #[error("{kind} id is longer than {MAX_ID_LEN} bytes")]
    TooLong {
        /// Which id
        kind: &'static str,
    },
    /// Holds a `/` or a control character, which store keys can't.
    #[error("{kind} id {id:?} may not contain '/' or control characters")]
    BadChar {
        /// Which id
        kind: &'static str,
        /// The id refused
        id: String,
    },
}

fn check(kind: &'static str, id: String) -> Result<String, IdError> {
    if id.trim().is_empty() {
        return Err(IdError::Empty { kind });
    }
    if id.len() > MAX_ID_LEN {
        return Err(IdError::TooLong { kind });
    }
    if id.chars().any(|c| c == '/' || c.is_control()) {
        return Err(IdError::BadChar { kind, id });
    }
    Ok(id)
}

macro_rules! string_id {
    ($(#[$doc:meta])* $name:ident, $kind:literal) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            /// `id`, once checked.
            ///
            /// # Errors
            /// [`IdError`] when `id` is empty, too long or holds a `/`.
            pub fn new(id: impl Into<String>) -> Result<Self, IdError> {
                check($kind, id.into()).map(Self)
            }

            /// The id as text.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = IdError;
            fn try_from(id: String) -> Result<Self, IdError> {
                Self::new(id)
            }
        }

        impl From<$name> for String {
            fn from(id: $name) -> Self {
                id.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

string_id!(
    /// A workflow.
    WorkflowId,
    "workflow"
);
string_id!(
    /// A node, unique within its workflow. The canvas names the nodes it
    /// adds (short random strings such as `n-3f9a`); validation refuses
    /// two of the same name.
    NodeId,
    "node"
);
string_id!(
    /// An edge, unique within its workflow, named by the canvas as nodes are.
    EdgeId,
    "edge"
);
string_id!(
    /// One run of a workflow.
    RunId,
    "run"
);

/// A workflow's version: 1 when made, one more with every graph edit. A
/// run records the version it ran.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct WorkflowVersion(pub u32);

impl WorkflowVersion {
    /// The version after this one.
    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

impl fmt::Display for WorkflowVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "v{}", self.0)
    }
}
