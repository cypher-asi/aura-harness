//! The Render Network tools: one [`RenderOp`] per tool, run in a
//! [`RenderSession`] (the backend, the ledger, the limits, the token and
//! who is calling).

mod args;
mod read;
mod schemas;
mod spend;

use super::api::{ApiCall, RenderApi};
use super::ledger::SpendLedger;
use super::limits::SpendLimits;
use super::{AccessToken, RenderError};
use serde_json::Value;
use std::sync::Arc;

/// What a tool's calls do, for the approval prompt and the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    /// Reads account, scene or job state, or works out an estimate.
    Read,
    /// Changes a job without spending (cancel).
    Write,
    /// Can spend credits.
    Spends,
}

/// One Render Network operation an agent can call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderOp {
    /// The account, its balance and this month's spend
    Account,
    /// Uploaded scenes
    ListScenes,
    /// Jobs
    ListJobs,
    /// One job
    JobStatus,
    /// What a job would cost
    Estimate,
    /// Cancel a job
    CancelJob,
    /// Submit a job
    CreateJob,
    /// Approve rendered frames
    ApproveFrames,
}

impl RenderOp {
    /// Every operation, reads first.
    pub const ALL: [Self; 8] = [
        Self::Account,
        Self::ListScenes,
        Self::ListJobs,
        Self::JobStatus,
        Self::Estimate,
        Self::CancelJob,
        Self::CreateJob,
        Self::ApproveFrames,
    ];

    /// The tool's local name; agents see it as `render_network_<name>`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::ListScenes => "list_scenes",
            Self::ListJobs => "list_jobs",
            Self::JobStatus => "job_status",
            Self::Estimate => "estimate",
            Self::CancelJob => "cancel_job",
            Self::CreateJob => "create_job",
            Self::ApproveFrames => "approve_frames",
        }
    }

    /// The operation whose local name is `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|op| op.name() == name)
    }

    /// Whether calls read, change or spend.
    #[must_use]
    pub const fn kind(self) -> ToolKind {
        match self {
            Self::Account
            | Self::ListScenes
            | Self::ListJobs
            | Self::JobStatus
            | Self::Estimate => ToolKind::Read,
            Self::CancelJob => ToolKind::Write,
            Self::CreateJob | Self::ApproveFrames => ToolKind::Spends,
        }
    }

    /// The API calls it can't work without. `estimate` needs none: it
    /// falls back to Render's formula.
    #[must_use]
    pub const fn needs(self) -> &'static [ApiCall] {
        match self {
            Self::Account => &[ApiCall::Account],
            Self::ListScenes => &[ApiCall::ListScenes],
            Self::ListJobs => &[ApiCall::ListJobs],
            Self::JobStatus => &[ApiCall::Job],
            Self::Estimate => &[],
            Self::CancelJob => &[ApiCall::CancelJob],
            // The balance is checked before every submit.
            Self::CreateJob => &[ApiCall::Account, ApiCall::CreateJob],
            Self::ApproveFrames => &[ApiCall::ApproveFrames],
        }
    }

    /// Whether `api` can make every call it needs: only such tools are
    /// offered to agents.
    #[must_use]
    pub fn is_backed_by(self, api: &dyn RenderApi) -> bool {
        self.needs().iter().all(|call| api.supports(*call))
    }

    /// What it tells the model, with the limits spelled out.
    #[must_use]
    pub fn description(self, limits: &SpendLimits) -> String {
        schemas::description(self, limits)
    }

    /// The JSON schema of its arguments.
    #[must_use]
    pub fn input_schema(self) -> Value {
        schemas::input_schema(self)
    }
}

/// What one tool call runs with.
#[derive(Clone)]
pub struct RenderSession {
    /// Render Network
    pub api: Arc<dyn RenderApi>,
    /// The jobs aura created
    pub ledger: Arc<SpendLedger>,
    /// The spending limits
    pub limits: SpendLimits,
    /// The access token
    pub token: AccessToken,
    /// The calling agent (hex id), or `unknown`
    pub agent: String,
}

impl RenderSession {
    /// Run `op` with `args`: its JSON answer, capped in size, or why it
    /// failed. Spending limits are checked before anything that spends
    /// is sent.
    ///
    /// # Errors
    /// Bad arguments, a refused limit, a call the backend can't make, a
    /// ledger that can't be read, and Render failures.
    pub async fn call(&self, op: RenderOp, args: &Value) -> Result<Value, RenderError> {
        if let Some(call) = op.needs().iter().find(|call| !self.api.supports(**call)) {
            return Err(RenderError::NotPublished { call: call.name() });
        }
        let answer = match op {
            RenderOp::Account => read::account(self).await,
            RenderOp::ListScenes => read::list_scenes(self, args).await,
            RenderOp::ListJobs => read::list_jobs(self, args).await,
            RenderOp::JobStatus => read::job_status(self, args).await,
            RenderOp::Estimate => read::estimate(self, args).await,
            RenderOp::CancelJob => spend::cancel_job(self, args).await,
            RenderOp::CreateJob => spend::create_job(self, args).await,
            RenderOp::ApproveFrames => spend::approve_frames(self, args).await,
        }?;
        Ok(crate::runpod::bounded(answer))
    }

    /// The name the model calls `op` by, for errors.
    fn tool(op: RenderOp) -> String {
        format!("render_network_{}", op.name())
    }
}
