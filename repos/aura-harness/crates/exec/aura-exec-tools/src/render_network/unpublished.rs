//! [`UnpublishedApi`]: the backend aura ships until Render publishes
//! its API reference. It can make no call, so it sends nothing to Render
//! and invents no endpoint.

use super::api::{Account, ApiCall, FrameSelection, Job, JobRequest, RenderApi, Scene};
use super::transfer::{OutputFile, PartReceipt, UploadPlan, UploadRequest};
use super::{AccessToken, RenderError};
use async_trait::async_trait;

/// The backend with no calls: every one is [`RenderError::NotPublished`].
#[derive(Debug, Clone, Copy, Default)]
pub struct UnpublishedApi;

fn not_published<T>(call: ApiCall) -> Result<T, RenderError> {
    Err(RenderError::NotPublished { call: call.name() })
}

#[async_trait]
impl RenderApi for UnpublishedApi {
    fn supports(&self, _call: ApiCall) -> bool {
        false
    }

    async fn account(&self, _token: &AccessToken) -> Result<Account, RenderError> {
        not_published(ApiCall::Account)
    }

    async fn list_scenes(&self, _token: &AccessToken) -> Result<Vec<Scene>, RenderError> {
        not_published(ApiCall::ListScenes)
    }

    async fn list_jobs(&self, _token: &AccessToken) -> Result<Vec<Job>, RenderError> {
        not_published(ApiCall::ListJobs)
    }

    async fn job(&self, _token: &AccessToken, _job_id: &str) -> Result<Job, RenderError> {
        not_published(ApiCall::Job)
    }

    async fn estimate(
        &self,
        _token: &AccessToken,
        _request: &JobRequest,
    ) -> Result<Option<f64>, RenderError> {
        not_published(ApiCall::Estimate)
    }

    async fn create_job(
        &self,
        _token: &AccessToken,
        _request: &JobRequest,
    ) -> Result<Job, RenderError> {
        not_published(ApiCall::CreateJob)
    }

    async fn approve_frames(
        &self,
        _token: &AccessToken,
        _job_id: &str,
        _frames: &FrameSelection,
    ) -> Result<(), RenderError> {
        not_published(ApiCall::ApproveFrames)
    }

    async fn cancel_job(&self, _token: &AccessToken, _job_id: &str) -> Result<(), RenderError> {
        not_published(ApiCall::CancelJob)
    }

    async fn start_upload(
        &self,
        _token: &AccessToken,
        _request: &UploadRequest,
    ) -> Result<UploadPlan, RenderError> {
        not_published(ApiCall::StartUpload)
    }

    async fn finish_upload(
        &self,
        _token: &AccessToken,
        _upload_id: &str,
        _parts: &[PartReceipt],
    ) -> Result<Scene, RenderError> {
        not_published(ApiCall::FinishUpload)
    }

    async fn job_outputs(
        &self,
        _token: &AccessToken,
        _job_id: &str,
    ) -> Result<Vec<OutputFile>, RenderError> {
        not_published(ApiCall::JobOutputs)
    }
}
