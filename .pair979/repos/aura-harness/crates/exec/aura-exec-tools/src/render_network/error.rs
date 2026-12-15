//! Errors from the Render Network tools. They reach the model as tool
//! failures, so each one names what failed and what to do about it, and
//! none carries the access token.

/// A Render Network call that did not produce a result.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum RenderError {
    /// The backend can't make this call: Render has not published the
    /// endpoint. Nothing was sent.
    #[error(
        "{call}: Render Network has not published this API call, so aura can't make it yet. \
         Render shares its API reference with accounts it granted API access (render.x.io > \
         Permissions > Request API Access). Nothing was sent; use Render's web app meanwhile"
    )]
    NotPublished {
        /// The call
        call: &'static str,
    },

    /// The token entered isn't usable; never carries the value.
    #[error("the Render Network access token {reason}")]
    InvalidToken {
        /// What is wrong with it
        reason: &'static str,
    },

    /// A tool's arguments don't fit.
    #[error("{tool}: {reason}")]
    InvalidArgs {
        /// The tool
        tool: String,
        /// What is wrong
        reason: String,
    },

    /// A spending limit refused the call; nothing was sent.
    #[error("{tool} refused by the spending limit: {reason}. Nothing was sent to Render Network")]
    Limit {
        /// The tool
        tool: String,
        /// Which limit, and how to raise it
        reason: String,
    },

    /// A transfer limit refused the call (size, disk, transfers at
    /// once); nothing was sent.
    #[error("{tool} refused: {reason}. Nothing was sent to Render Network")]
    TransferLimit {
        /// The tool
        tool: String,
        /// Which limit, and what to do
        reason: String,
    },

    /// Render rejected the token for this call.
    #[error(
        "{call}: Render Network rejected the access token (HTTP {status}). Check it under \
         Integrations > Render Network, and that it has the scope this call needs"
    )]
    Unauthorized {
        /// The call
        call: &'static str,
        /// The HTTP status
        status: u16,
    },

    /// What was asked for doesn't exist.
    #[error("{call}: {what} not found on Render Network")]
    NotFound {
        /// The call
        call: &'static str,
        /// What was looked for
        what: String,
    },

    /// Render answered with an error.
    #[error("{call}: Render Network returned HTTP {status}: {detail}")]
    Api {
        /// The call
        call: &'static str,
        /// The HTTP status
        status: u16,
        /// Render's message, cut short
        detail: String,
    },

    /// No answer in time.
    #[error("{call}: Render Network did not answer within {secs}s")]
    Timeout {
        /// The call
        call: &'static str,
        /// The time limit
        secs: u64,
    },

    /// Render couldn't be reached.
    #[error("{call}: could not reach Render Network: {reason}")]
    Unreachable {
        /// The call
        call: &'static str,
        /// Why
        reason: String,
    },

    /// Render answered something the client doesn't understand. Never
    /// guessed around.
    #[error("{call}: unexpected response from Render Network: {reason}")]
    BadResponse {
        /// The call
        call: &'static str,
        /// What was unexpected
        reason: String,
    },

    /// The spend ledger can't be read or written.
    #[error(
        "the Render Network spend ledger at {path}: {reason}. Spending is refused until it can \
         be read, so the month's spend isn't forgotten"
    )]
    Ledger {
        /// The ledger file
        path: String,
        /// What failed
        reason: String,
    },
}

impl RenderError {
    pub(crate) fn invalid(tool: &str, reason: impl Into<String>) -> Self {
        Self::InvalidArgs {
            tool: tool.to_string(),
            reason: reason.into(),
        }
    }

    pub(crate) fn transfer_limit(tool: &str, reason: impl Into<String>) -> Self {
        Self::TransferLimit {
            tool: tool.to_string(),
            reason: reason.into(),
        }
    }

    pub(crate) fn limit(tool: &str, reason: impl Into<String>) -> Self {
        Self::Limit {
            tool: tool.to_string(),
            reason: reason.into(),
        }
    }
}
