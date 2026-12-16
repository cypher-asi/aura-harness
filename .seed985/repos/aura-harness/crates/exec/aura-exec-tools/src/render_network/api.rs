//! The seam: [`RenderApi`], every call the tools make to Render
//! Network, and the domain types those calls carry.
//!
//! Render's job API is approval-only and its reference isn't public,
//! so the types hold only what Render's public docs describe (renderers,
//! tiers and their GPU and VRAM choices, frame ranges, credits). A
//! backend says which calls it can make ([`RenderApi::supports`]); the
//! tools it can't back are not offered to agents.

use super::transfer::{OutputFile, PartReceipt, UploadPlan, UploadRequest};
use super::{AccessToken, RenderError};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

/// One call to Render Network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApiCall {
    /// The account and its credit balance
    Account,
    /// Uploaded scenes
    ListScenes,
    /// Jobs
    ListJobs,
    /// One job
    Job,
    /// Render's own estimate for a job
    Estimate,
    /// Submit a job: spends credits
    CreateJob,
    /// Approve rendered frames: may charge credits
    ApproveFrames,
    /// Cancel a job
    CancelJob,
    /// Start a scene upload: presigned part URLs
    StartUpload,
    /// Finish a scene upload with the parts' receipts
    FinishUpload,
    /// A job's output files: presigned download URLs
    JobOutputs,
}

impl ApiCall {
    /// Every call.
    pub const ALL: [Self; 11] = [
        Self::Account,
        Self::ListScenes,
        Self::ListJobs,
        Self::Job,
        Self::Estimate,
        Self::CreateJob,
        Self::ApproveFrames,
        Self::CancelJob,
        Self::StartUpload,
        Self::FinishUpload,
        Self::JobOutputs,
    ];

    /// Its name in errors.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::ListScenes => "list scenes",
            Self::ListJobs => "list jobs",
            Self::Job => "get job",
            Self::Estimate => "estimate",
            Self::CreateJob => "create job",
            Self::ApproveFrames => "approve frames",
            Self::CancelJob => "cancel job",
            Self::StartUpload => "start upload",
            Self::FinishUpload => "finish upload",
            Self::JobOutputs => "job outputs",
        }
    }
}

/// The renderers Render runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Renderer {
    /// Blender Cycles
    Cycles,
    /// Octane
    Octane,
    /// Redshift (Cinema 4D)
    Redshift,
}

impl Renderer {
    /// `name`, any case.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "cycles" => Some(Self::Cycles),
            "octane" => Some(Self::Octane),
            "redshift" => Some(Self::Redshift),
            _ => None,
        }
    }
}

/// A render tier that can be picked in a job (Trusted Partners is by
/// contract only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// Tier 3: 1-4 GPUs, 3-11 GB VRAM
    Economy,
    /// Tier 2: 1-8 GPUs (Redshift 1-4), 3-32 GB VRAM
    Priority,
}

impl Tier {
    /// `name`, any case.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "economy" => Some(Self::Economy),
            "priority" => Some(Self::Priority),
            _ => None,
        }
    }

    /// Its name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Economy => "economy",
            Self::Priority => "priority",
        }
    }

    /// Most GPUs per node the job form offers for it.
    #[must_use]
    pub const fn max_gpus(self, renderer: Option<Renderer>) -> u32 {
        match (self, renderer) {
            (Self::Economy, _) | (Self::Priority, Some(Renderer::Redshift)) => 4,
            (Self::Priority, _) => 8,
        }
    }

    /// The minimum-VRAM choices, in GB, the job form offers for it.
    #[must_use]
    pub const fn vram_choices(self) -> &'static [u32] {
        match self {
            Self::Economy => &[3, 6, 8, 11],
            Self::Priority => &[3, 6, 8, 11, 16, 24, 32],
        }
    }
}

/// Frames `first` to `last`, both included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FrameRange {
    /// First frame
    pub first: u32,
    /// Last frame, at least `first`
    pub last: u32,
}

impl FrameRange {
    /// How many frames.
    #[must_use]
    pub const fn count(self) -> u32 {
        self.last.saturating_sub(self.first).saturating_add(1)
    }
}

/// A job to submit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JobRequest {
    /// The uploaded scene
    pub scene_id: String,
    /// The render target in the scene, when it has several
    pub target: Option<String>,
    /// The scene's renderer, when known (Redshift caps Priority's GPUs)
    pub renderer: Option<Renderer>,
    /// Frames to render
    pub frames: FrameRange,
    /// Width and height, when not the scene's own
    pub resolution: Option<(u32, u32)>,
    /// Tier
    pub tier: Tier,
    /// Most GPUs per node
    pub max_gpus: u32,
    /// Minimum node VRAM in GB, if any
    pub min_vram_gb: Option<u32>,
    /// Render's Auto Approve: frames are approved (and downloadable)
    /// without review
    pub auto_approve: bool,
}

/// The account.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Account {
    /// Account id
    pub id: String,
    /// Email, if Render gives it
    pub email: Option<String>,
    /// Credits available (1 credit = 1 EUR), if Render gives it
    pub balance_credits: Option<f64>,
}

/// An uploaded scene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    /// Scene id
    pub id: String,
    /// Name
    pub name: String,
    /// Renderer, if known
    pub renderer: Option<Renderer>,
    /// Whether it is processed and can be used by jobs
    pub ready: bool,
    /// Render targets in it
    pub targets: Vec<String>,
}

/// Where a job is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    /// Waiting for nodes
    Queued,
    /// Rendering
    Rendering,
    /// Rendered frames wait for approval
    AwaitingApproval,
    /// Finished
    Finished,
    /// Failed
    Failed,
    /// Cancelled
    Cancelled,
}

impl JobState {
    /// Whether it may still run up cost.
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Rendering)
    }
}

/// A job.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Job {
    /// Job id
    pub id: String,
    /// Its scene, if known
    pub scene_id: Option<String>,
    /// Where it is
    pub state: JobState,
    /// Frames rendered so far, if known
    pub frames_done: Option<u32>,
    /// Frames in the job, if known
    pub frames_total: Option<u32>,
    /// Credits it has cost so far, if Render reports it
    pub cost_credits: Option<f64>,
}

/// Which frames to approve.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameSelection {
    /// Every frame awaiting approval
    All,
    /// These frames
    Frames(Vec<u32>),
}

/// Render Network, as the tools see it. The only way the tools reach
/// Render: a backend that speaks Render's API implements it once the
/// reference is published; tests implement it with a fake.
///
/// Implementations send the token only to Render, never log it, and
/// never put it in an error. Each call is bounded in time by the caller.
#[async_trait]
pub trait RenderApi: Send + Sync {
    /// Whether this backend can make `call`. Tools needing a call it
    /// can't make are not offered.
    fn supports(&self, call: ApiCall) -> bool;

    /// The account and its balance.
    async fn account(&self, token: &AccessToken) -> Result<Account, RenderError>;

    /// Uploaded scenes.
    async fn list_scenes(&self, token: &AccessToken) -> Result<Vec<Scene>, RenderError>;

    /// Jobs, newest first.
    async fn list_jobs(&self, token: &AccessToken) -> Result<Vec<Job>, RenderError>;

    /// Job `job_id`.
    async fn job(&self, token: &AccessToken, job_id: &str) -> Result<Job, RenderError>;

    /// Render's estimate for `request` in credits; `None` when it gives
    /// none.
    async fn estimate(
        &self,
        token: &AccessToken,
        request: &JobRequest,
    ) -> Result<Option<f64>, RenderError>;

    /// Submit `request`. Spends credits.
    async fn create_job(
        &self,
        token: &AccessToken,
        request: &JobRequest,
    ) -> Result<Job, RenderError>;

    /// Approve `frames` of job `job_id`. May charge credits.
    async fn approve_frames(
        &self,
        token: &AccessToken,
        job_id: &str,
        frames: &FrameSelection,
    ) -> Result<(), RenderError>;

    /// Cancel job `job_id`. Work already rendered is still billed.
    async fn cancel_job(&self, token: &AccessToken, job_id: &str) -> Result<(), RenderError>;

    /// Start uploading the archive `request` describes: where each part
    /// goes. The caller checks the plan ([`UploadPlan::check`]) before
    /// sending a byte.
    async fn start_upload(
        &self,
        token: &AccessToken,
        request: &UploadRequest,
    ) -> Result<UploadPlan, RenderError>;

    /// Finish upload `upload_id` with every part's receipt: the scene it
    /// made.
    async fn finish_upload(
        &self,
        token: &AccessToken,
        upload_id: &str,
        parts: &[PartReceipt],
    ) -> Result<Scene, RenderError>;

    /// Job `job_id`'s output files so far, approved or not, each with
    /// where to download it.
    async fn job_outputs(
        &self,
        token: &AccessToken,
        job_id: &str,
    ) -> Result<Vec<OutputFile>, RenderError>;
}
