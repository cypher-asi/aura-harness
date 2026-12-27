//! Only the fleet's fenced queue operations are available on a candidate.
use super::{refused, Action, CloudResult, ManagedCandidate, REFRESH};
use aura_exec_merge_queue::runner::{
    ActAnswer, ActRequest, DrainRequest, EnqueueAnswer, EnqueueRequest, RunnerApi, RunnerError,
    RunnerPage, RunnerSpec,
};
use aura_exec_merge_queue::{LogChunk, LogQuery, MergeEntry};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::time::Duration;
use tokio::time::Instant;

impl ManagedCandidate {
    async fn call(&self, action: Action<'_>) -> CloudResult<Value> {
        let epoch = self.epoch.ok_or_else(refused)?;
        // Coalesce concurrent renewals. Leave the deadline overdue on any
        // failure so the next caller retries before sending its own action.
        // The installed guest renews independently. A following hub
        // has no authority to rotate the runner's credentials.
        if self.provider.grant.is_none() {
            let mut deadline = self.refresh_at.lock().await;
            if Instant::now() >= *deadline {
                let (result, trace) = self.pinned(Action::Refresh, epoch).await?;
                self.pins
                    .page(result)
                    .map_err(|_| Action::Refresh.invalid_reply(trace))?;
                *deadline = Instant::now() + REFRESH;
            }
        }
        self.pinned(action, epoch).await.map(|(result, _)| result)
    }

    async fn request<T: DeserializeOwned>(&self, action: Action<'_>) -> Result<T, RunnerError> {
        self.call(action)
            .await
            .and_then(|result| serde_json::from_value(result).map_err(|_| refused()))
            .map_err(|e| RunnerError(e.to_string()))
    }

    async fn request_page(&self, action: Action<'_>) -> Result<RunnerPage, RunnerError> {
        self.call(action)
            .await
            .and_then(|result| self.pins.page(result))
            .map_err(|e| RunnerError(e.to_string()))
    }
}

#[async_trait::async_trait]
impl RunnerApi for ManagedCandidate {
    async fn page(&self, finished: usize) -> Result<RunnerPage, RunnerError> {
        self.request_page(Action::Page { finished }).await
    }

    async fn enqueue(&self, request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError> {
        self.request(Action::Entries(request)).await
    }

    async fn act(&self, request: &ActRequest) -> Result<ActAnswer, RunnerError> {
        self.request(Action::Act(request)).await
    }

    async fn log(&self, query: &LogQuery) -> Result<Option<LogChunk>, RunnerError> {
        self.request(Action::Log(query)).await
    }

    async fn drain(&self, hold: Duration) -> Result<bool, RunnerError> {
        self.request(Action::Drain(DrainRequest {
            hold_secs: hold.as_secs(),
        }))
        .await
    }

    async fn release_if_drained(&self) -> Result<RunnerPage, RunnerError> {
        self.request_page(Action::ReleaseIfDrained).await
    }

    async fn start(&self, _: &RunnerSpec) -> Result<RunnerPage, RunnerError> {
        Err(RunnerError(
            "managed runner cannot be started directly".into(),
        ))
    }

    async fn handoff(&self, _: Vec<MergeEntry>) -> Result<usize, RunnerError> {
        Err(RunnerError(
            "managed runner requires a staged journal".into(),
        ))
    }

    async fn release(&self) -> Result<RunnerPage, RunnerError> {
        Err(RunnerError(
            "managed runner requires release-if-drained".into(),
        ))
    }
}
