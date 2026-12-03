//! The shipped backend: it makes no call, so nothing reaches Render.

use super::support::*;
use crate::render_network::transfer::{ArchiveKind, UploadRequest};
use crate::render_network::Renderer;
use crate::render_network::{
    AccessToken, ApiCall, FrameRange, FrameSelection, JobRequest, RenderApi, RenderError, RenderOp,
    SpendLedger, Tier, UnpublishedApi,
};
use serde_json::json;
use std::sync::Arc;

#[tokio::test]
async fn every_call_is_not_published() {
    let api = UnpublishedApi;
    let token = AccessToken::new(TOKEN).unwrap();
    let request = JobRequest {
        scene_id: "s".to_string(),
        target: None,
        renderer: None,
        frames: FrameRange { first: 1, last: 1 },
        resolution: None,
        tier: Tier::Economy,
        max_gpus: 1,
        min_vram_gb: None,
        auto_approve: false,
    };
    let upload = UploadRequest {
        name: "shot.zip".to_string(),
        size: 1,
        renderer: Renderer::Cycles,
        kind: ArchiveKind::Zip,
    };
    let errors = [
        api.account(&token).await.err(),
        api.list_scenes(&token).await.err(),
        api.list_jobs(&token).await.err(),
        api.job(&token, "j").await.err(),
        api.estimate(&token, &request).await.err(),
        api.create_job(&token, &request).await.err(),
        api.approve_frames(&token, "j", &FrameSelection::All)
            .await
            .err(),
        api.cancel_job(&token, "j").await.err(),
        api.start_upload(&token, &upload).await.err(),
        api.finish_upload(&token, "u", &[]).await.err(),
        api.job_outputs(&token, "j").await.err(),
    ];
    for (call, error) in ApiCall::ALL.into_iter().zip(errors) {
        assert!(!api.supports(call));
        assert_eq!(error, Some(RenderError::NotPublished { call: call.name() }));
    }
}

#[tokio::test]
async fn only_the_estimate_is_backed_and_it_works_locally() {
    let backed: Vec<RenderOp> = RenderOp::ALL
        .into_iter()
        .filter(|op| op.is_backed_by(&UnpublishedApi))
        .collect();
    assert_eq!(backed, [RenderOp::Estimate]);

    let ledger = Arc::new(SpendLedger::in_memory(clock()));
    let session = session_with(Arc::new(UnpublishedApi), limits(), ledger);
    let answer = call_ok(&session, RenderOp::Estimate, job_args()).await;
    assert_eq!(answer["estimate"]["credits"], 10.0);
    for op in RenderOp::ALL
        .into_iter()
        .filter(|op| *op != RenderOp::Estimate)
    {
        let error = call_err(&session, op, json!({})).await;
        assert!(
            error.contains("has not published this API call"),
            "{}: {error}",
            op.name()
        );
    }
}
