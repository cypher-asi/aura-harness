//! The node client as the client of the merge queue runner the node
//! hosts (`/v1/queue/*`, `docs/merge-queue-runner.md` §3–4).

use super::NodeClient;
use aura_exec_merge_queue::runner::{
    ActAnswer, ActRequest, EnqueueAnswer, EnqueueRequest, Handoff, RunnerApi, RunnerError,
    RunnerPage, RunnerSpec,
};
use aura_exec_merge_queue::MergeEntry;
use std::time::Duration;

/// Longest a restart may take: the old runner gets 30 s to stop before
/// it is aborted, then the new one opens its queue.
const RESTART_TIMEOUT: Duration = Duration::from_secs(2 * 60);

fn runner_error(error: &crate::CloudError) -> RunnerError {
    RunnerError(error.to_string())
}

#[async_trait::async_trait]
impl RunnerApi for NodeClient {
    async fn start(&self, spec: &RunnerSpec) -> Result<RunnerPage, RunnerError> {
        let url = format!("{}/v1/queue/start", self.base);
        self.read("queue start", self.http.post(url).json(spec))
            .await
            .map_err(|e| runner_error(&e))
    }

    async fn enqueue(&self, request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError> {
        let url = format!("{}/v1/queue/entries", self.base);
        self.read("queue enqueue", self.http.post(url).json(request))
            .await
            .map_err(|e| runner_error(&e))
    }

    async fn page(&self, finished: usize) -> Result<RunnerPage, RunnerError> {
        let url = format!("{}/v1/queue/page", self.base);
        let request = self
            .http
            .get(url)
            .query(&[("finished", finished.to_string())]);
        self.read("queue page", request)
            .await
            .map_err(|e| runner_error(&e))
    }

    async fn handoff(&self, entries: Vec<MergeEntry>) -> Result<usize, RunnerError> {
        let url = format!("{}/v1/queue/handoff", self.base);
        let body = Handoff { entries };
        self.read("queue handoff", self.http.post(url).json(&body))
            .await
            .map_err(|e| runner_error(&e))
    }

    async fn act(&self, request: &ActRequest) -> Result<ActAnswer, RunnerError> {
        let url = format!("{}/v1/queue/act", self.base);
        self.read("queue act", self.http.post(url).json(request))
            .await
            .map_err(|e| runner_error(&e))
    }

    async fn release(&self) -> Result<RunnerPage, RunnerError> {
        let url = format!("{}/v1/queue/release", self.base);
        self.read("queue release", self.http.post(url))
            .await
            .map_err(|e| runner_error(&e))
    }

    /// A node from before `/v1/queue/restart` answers `404`: an error, and
    /// the hub starts the runner instead.
    async fn restart(&self) -> Result<RunnerPage, RunnerError> {
        let url = format!("{}/v1/queue/restart", self.base);
        let request = self.http.post(url).timeout(RESTART_TIMEOUT);
        self.read("queue restart", request)
            .await
            .map_err(|e| runner_error(&e))
    }
}
