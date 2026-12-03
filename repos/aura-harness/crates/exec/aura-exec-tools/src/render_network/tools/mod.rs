//! The Render Network tools: one [`RenderOp`] per tool, run in a
//! [`RenderSession`] (the backend, the ledger, the limits, the token and
//! who is calling).

pub(crate) mod args;
pub(crate) mod node_steps;
mod read;
mod schemas;
mod spend;
pub(crate) mod transfer;

use super::api::{ApiCall, RenderApi};
use super::ledger::SpendLedger;
use super::limits::SpendLimits;
use super::transfer::{TransferLimits, Transfers};
use super::{AccessToken, RenderError};
use serde_json::Value;
use std::path::PathBuf;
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
    /// Where this agent's uploads and downloads are
    TransferStatus,
    /// Upload a scene archive from the workspace
    UploadScene,
    /// Download a job's approved frames into the workspace
    DownloadOutputs,
    /// Cancel a job
    CancelJob,
    /// Submit a job
    CreateJob,
    /// Approve rendered frames
    ApproveFrames,
}

impl RenderOp {
    /// Every operation, reads first.
    pub const ALL: [Self; 11] = [
        Self::Account,
        Self::ListScenes,
        Self::ListJobs,
        Self::JobStatus,
        Self::Estimate,
        Self::TransferStatus,
        Self::UploadScene,
        Self::DownloadOutputs,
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
            Self::TransferStatus => "transfer_status",
            Self::UploadScene => "upload_scene",
            Self::DownloadOutputs => "download_outputs",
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
            | Self::Estimate
            | Self::TransferStatus => ToolKind::Read,
            Self::CancelJob | Self::UploadScene | Self::DownloadOutputs => ToolKind::Write,
            Self::CreateJob | Self::ApproveFrames => ToolKind::Spends,
        }
    }

    /// The API calls it can't work without. `estimate` needs none: it
    /// falls back to Render's formula; nor does `transfer_status`, which
    /// reads the transfers table.
    #[must_use]
    pub const fn needs(self) -> &'static [ApiCall] {
        match self {
            Self::Account => &[ApiCall::Account],
            Self::ListScenes => &[ApiCall::ListScenes],
            Self::ListJobs => &[ApiCall::ListJobs],
            Self::JobStatus => &[ApiCall::Job],
            Self::Estimate | Self::TransferStatus => &[],
            Self::UploadScene => &[ApiCall::StartUpload, ApiCall::FinishUpload],
            Self::DownloadOutputs => &[ApiCall::JobOutputs],
            Self::CancelJob => &[ApiCall::CancelJob],
            // The balance is checked before every submit.
            Self::CreateJob => &[ApiCall::Account, ApiCall::CreateJob],
            Self::ApproveFrames => &[ApiCall::ApproveFrames],
        }
    }

    /// Whether `api` can make every call it needs: only such tools are
    /// offered to agents. `transfer_status` is offered with either
    /// transfer tool, since there is nothing to follow without one.
    #[must_use]
    pub fn is_backed_by(self, api: &dyn RenderApi) -> bool {
        if self == Self::TransferStatus {
            return Self::UploadScene.is_backed_by(api) || Self::DownloadOutputs.is_backed_by(api);
        }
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
    /// The calling agent's workspace, where transfers read and write;
    /// `None` when the caller has none (transfers are refused)
    pub workspace: Option<PathBuf>,
    /// Whether the call came from a cloud machine through the hub
    pub from_cloud: bool,
    /// Running and recent transfers
    pub transfers: Arc<Transfers>,
    /// How big transfers may be
    pub transfer_limits: TransferLimits,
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
        if !op.is_backed_by(self.api.as_ref()) {
            let needs = match op {
                RenderOp::TransferStatus => RenderOp::DownloadOutputs.needs(),
                other => other.needs(),
            };
            let call = needs.iter().find(|call| !self.api.supports(**call));
            let call = call.map_or("transfer", |call| call.name());
            return Err(RenderError::NotPublished { call });
        }
        if let Some(answer) = self.transfer_step(op, args).await {
            // A machine's step, not the model's answer: not cut, but
            // checked against what a machine can be sent.
            return answer;
        }
        let answer = match op {
            RenderOp::Account => read::account(self).await,
            RenderOp::ListScenes => read::list_scenes(self, args).await,
            RenderOp::ListJobs => read::list_jobs(self, args).await,
            RenderOp::JobStatus => read::job_status(self, args).await,
            RenderOp::Estimate => read::estimate(self, args).await,
            RenderOp::TransferStatus => transfer::status(self, args),
            RenderOp::UploadScene => transfer::upload_scene(self, args).await,
            RenderOp::DownloadOutputs => transfer::download_outputs(self, args).await,
            RenderOp::CancelJob => spend::cancel_job(self, args).await,
            RenderOp::CreateJob => spend::create_job(self, args).await,
            RenderOp::ApproveFrames => spend::approve_frames(self, args).await,
        }?;
        Ok(crate::runpod::bounded(answer))
    }

    /// A transfer call that isn't a plain local one (phase R4): a cloud
    /// machine's step, a cloud call without one, or a step from a local
    /// caller. `None` for every other call.
    async fn transfer_step(
        &self,
        op: RenderOp,
        args: &Value,
    ) -> Option<Result<Value, RenderError>> {
        let is_transfer = matches!(
            op,
            RenderOp::UploadScene | RenderOp::DownloadOutputs | RenderOp::TransferStatus
        );
        if !is_transfer || (!self.from_cloud && !node_steps::has_step(args)) {
            return None;
        }
        let tool = Self::tool(op);
        Some(match (op, self.from_cloud) {
            (_, false) => Err(RenderError::invalid(
                &tool,
                "transfer steps come only from cloud machines",
            )),
            (RenderOp::UploadScene, true) => node_steps::upload(self, args).await,
            (RenderOp::DownloadOutputs, true) => node_steps::download(self, args).await,
            (_, true) => Err(RenderError::invalid(
                &tool,
                "a cloud machine keeps its own transfers; this runs on the machine",
            )),
        })
    }

    /// The name the model calls `op` by, for errors.
    fn tool(op: RenderOp) -> String {
        format!("render_network_{}", op.name())
    }
}
