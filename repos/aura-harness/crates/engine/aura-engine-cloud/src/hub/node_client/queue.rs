//! The node client as the client of the merge queue runner the node
//! hosts (`/v1/queue/*`, `docs/merge-queue-runner.md` §3–4).

use super::NodeClient;
use aura_exec_merge_queue::runner::{
    ActAnswer, ActRequest, EnqueueAnswer, EnqueueRequest, Handoff, RunnerApi, RunnerError,
    RunnerPage, RunnerSpec,
};
use aura_exec_merge_queue::MergeEntry;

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
}
