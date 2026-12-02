//! [`FakeRender`]: an in-memory Render Network for tests, here and in
//! the integration's crate. Hidden from docs; not a backend.
//!
//! Render's wire format isn't published, so the tests fake the
//! [`RenderApi`] seam rather than a guessed HTTP server.

use super::api::{Account, ApiCall, FrameSelection, Job, JobRequest, JobState, RenderApi, Scene};
use super::{AccessToken, RenderError};
use async_trait::async_trait;
use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, PoisonError};

#[derive(Debug)]
struct State {
    account: Account,
    scenes: Vec<Scene>,
    jobs: Vec<Job>,
    estimate: Option<f64>,
    calls: Vec<ApiCall>,
    created: Vec<JobRequest>,
}

/// A Render Network in memory. Every call needs the token it was made
/// with, else it is [`RenderError::Unauthorized`]; every call is
/// recorded, refused ones included.
#[derive(Debug)]
pub struct FakeRender {
    token: String,
    supported: HashSet<ApiCall>,
    state: Mutex<State>,
}

impl FakeRender {
    /// A fake accepting `token`, supporting every call, with an account
    /// holding 100 credits, no scenes or jobs, and no estimates.
    #[must_use]
    pub fn new(token: &str) -> Self {
        Self {
            token: token.to_string(),
            supported: ApiCall::ALL.into_iter().collect(),
            state: Mutex::new(State {
                account: Account {
                    id: "acct-1".to_string(),
                    email: Some("artist@example.com".to_string()),
                    balance_credits: Some(100.0),
                },
                scenes: Vec::new(),
                jobs: Vec::new(),
                estimate: None,
                calls: Vec::new(),
                created: Vec::new(),
            }),
        }
    }

    /// This fake without `calls`.
    #[must_use]
    pub fn without(mut self, calls: &[ApiCall]) -> Self {
        for call in calls {
            self.supported.remove(call);
        }
        self
    }

    /// This fake with `balance` (`None`: Render gives none).
    #[must_use]
    pub fn with_balance(self, balance: Option<f64>) -> Self {
        self.state().account.balance_credits = balance;
        self
    }

    /// This fake answering estimates with `credits`.
    #[must_use]
    pub fn with_estimate(self, credits: Option<f64>) -> Self {
        self.state().estimate = credits;
        self
    }

    /// This fake with `scene` uploaded.
    #[must_use]
    pub fn with_scene(self, scene: Scene) -> Self {
        self.state().scenes.push(scene);
        self
    }

    /// This fake with `job`.
    #[must_use]
    pub fn with_job(self, job: Job) -> Self {
        self.state().jobs.push(job);
        self
    }

    /// Report job `job_id` as having cost `credits` so far.
    pub fn set_cost(&self, job_id: &str, credits: f64) {
        if let Some(job) = self.state().jobs.iter_mut().find(|job| job.id == job_id) {
            job.cost_credits = Some(credits);
        }
    }

    /// Every call made, in order.
    #[must_use]
    pub fn calls(&self) -> Vec<ApiCall> {
        self.state().calls.clone()
    }

    /// How many times `call` was made.
    #[must_use]
    pub fn count(&self, call: ApiCall) -> usize {
        self.state().calls.iter().filter(|c| **c == call).count()
    }

    /// The jobs submitted.
    #[must_use]
    pub fn created(&self) -> Vec<JobRequest> {
        self.state().created.clone()
    }

    /// Job `job_id`'s state now.
    #[must_use]
    pub fn job_state(&self, job_id: &str) -> Option<JobState> {
        self.state()
            .jobs
            .iter()
            .find(|job| job.id == job_id)
            .map(|job| job.state)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Record `call` and check it may be made with `token`.
    fn enter(
        &self,
        call: ApiCall,
        token: &AccessToken,
    ) -> Result<MutexGuard<'_, State>, RenderError> {
        let mut state = self.state();
        state.calls.push(call);
        if !self.supported.contains(&call) {
            return Err(RenderError::NotPublished { call: call.name() });
        }
        if !token.matches(&self.token) {
            return Err(RenderError::Unauthorized {
                call: call.name(),
                status: 401,
            });
        }
        Ok(state)
    }
}

fn not_found(call: ApiCall, job_id: &str) -> RenderError {
    RenderError::NotFound {
        call: call.name(),
        what: format!("job {job_id}"),
    }
}

#[async_trait]
impl RenderApi for FakeRender {
    fn supports(&self, call: ApiCall) -> bool {
        self.supported.contains(&call)
    }

    async fn account(&self, token: &AccessToken) -> Result<Account, RenderError> {
        Ok(self.enter(ApiCall::Account, token)?.account.clone())
    }

    async fn list_scenes(&self, token: &AccessToken) -> Result<Vec<Scene>, RenderError> {
        Ok(self.enter(ApiCall::ListScenes, token)?.scenes.clone())
    }

    async fn list_jobs(&self, token: &AccessToken) -> Result<Vec<Job>, RenderError> {
        Ok(self.enter(ApiCall::ListJobs, token)?.jobs.clone())
    }

    async fn job(&self, token: &AccessToken, job_id: &str) -> Result<Job, RenderError> {
        let state = self.enter(ApiCall::Job, token)?;
        let job = state.jobs.iter().find(|job| job.id == job_id);
        job.cloned().ok_or_else(|| not_found(ApiCall::Job, job_id))
    }

    async fn estimate(
        &self,
        token: &AccessToken,
        _request: &JobRequest,
    ) -> Result<Option<f64>, RenderError> {
        Ok(self.enter(ApiCall::Estimate, token)?.estimate)
    }

    async fn create_job(
        &self,
        token: &AccessToken,
        request: &JobRequest,
    ) -> Result<Job, RenderError> {
        let mut state = self.enter(ApiCall::CreateJob, token)?;
        let job = Job {
            id: format!("job-{}", state.created.len() + 1),
            scene_id: Some(request.scene_id.clone()),
            state: JobState::Queued,
            frames_done: Some(0),
            frames_total: Some(request.frames.count()),
            cost_credits: None,
        };
        state.created.push(request.clone());
        state.jobs.push(job.clone());
        Ok(job)
    }

    async fn approve_frames(
        &self,
        token: &AccessToken,
        job_id: &str,
        _frames: &FrameSelection,
    ) -> Result<(), RenderError> {
        let state = self.enter(ApiCall::ApproveFrames, token)?;
        if state.jobs.iter().any(|job| job.id == job_id) {
            Ok(())
        } else {
            Err(not_found(ApiCall::ApproveFrames, job_id))
        }
    }

    async fn cancel_job(&self, token: &AccessToken, job_id: &str) -> Result<(), RenderError> {
        let mut state = self.enter(ApiCall::CancelJob, token)?;
        let job = state.jobs.iter_mut().find(|job| job.id == job_id);
        let job = job.ok_or_else(|| not_found(ApiCall::CancelJob, job_id))?;
        job.state = JobState::Cancelled;
        Ok(())
    }
}
