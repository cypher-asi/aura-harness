//! [`RunnerApi`]: a runner as the hub calls it, and the in-process
//! runner's side of it.

use super::{
    ActAnswer, ActRequest, EnqueueAnswer, EnqueueRequest, PreshipJob, PreshipRequest, QueueRunner,
    RunnerError, RunnerPage, RunnerSpec, RELEASE_PAGE,
};
use crate::entry::MergeEntry;

/// A runner as its client (the hub) calls it: over HTTP through the
/// node client, or in this process.
#[async_trait::async_trait]
pub trait RunnerApi: Send + Sync {
    /// Start the runner `spec` says (the one running when the same).
    async fn start(&self, spec: &RunnerSpec) -> Result<RunnerPage, RunnerError>;
    /// Queue a push; the answer names the entry, as the runner does.
    async fn enqueue(&self, request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError>;
    /// The queue with its newest `finished` finished entries.
    async fn page(&self, finished: usize) -> Result<RunnerPage, RunnerError>;
    /// Take in the entries another queue ran; how many changed.
    async fn handoff(&self, entries: Vec<MergeEntry>) -> Result<usize, RunnerError>;
    /// Stop landing and give the lease up; the queue as it ended.
    async fn release(&self) -> Result<RunnerPage, RunnerError>;
    /// Release only while idle and drained. Network clients must delegate the
    /// check to the node, never fall back to unconditional release.
    async fn release_if_drained(&self) -> Result<RunnerPage, RunnerError> {
        let page = self.page(0).await?;
        if !page.drained
            || page
                .entries
                .iter()
                .any(|e| e.status == crate::MergeStatus::Running)
        {
            return Err(RunnerError("runner not idle and drained".to_string()));
        }
        self.release().await
    }
    /// Its live feed ([`crate::live`]): what it sent so far, then each
    /// event as it happens, until the receiver is dropped or the runner
    /// goes. A runner that doesn't know the call refuses it.
    async fn live(&self) -> Result<tokio::sync::mpsc::Receiver<crate::LiveEvent>, RunnerError> {
        Err(RunnerError("this runner has no live feed".to_string()))
    }

    /// Replace the runner with a fresh one of the same spec, which keeps
    /// the lease and recovers what the old one left running; its queue.
    /// A runner that doesn't know the call refuses it.
    async fn restart(&self) -> Result<RunnerPage, RunnerError> {
        Err(RunnerError(
            "this runner can't be restarted in place".to_string(),
        ))
    }
    /// Part of a run's whole log ([`crate::live::RunLogs`]); `None` when
    /// there is no such log. A runner that doesn't know the call refuses it.
    async fn log(
        &self,
        query: &crate::live::LogQuery,
    ) -> Result<Option<crate::live::LogChunk>, RunnerError> {
        let _ = query;
        Err(RunnerError("this runner keeps no run logs".to_string()))
    }

    /// Finish the run under way and start no other for `hold`, renewed
    /// by each ask; a zero hold ends it
    /// ([`crate::processor::MergeQueue::drain_for`]).
    /// Whether it is drained now. A runner that doesn't know the call
    /// refuses it.
    async fn drain(&self, hold: std::time::Duration) -> Result<bool, RunnerError> {
        let _ = hold;
        Err(RunnerError("this runner can't be drained".to_string()))
    }
    /// Make a change by hand ([`crate::QueueAction`]). A runner that
    /// doesn't know the call refuses it.
    async fn act(&self, request: &ActRequest) -> Result<ActAnswer, RunnerError> {
        let _ = request;
        Err(RunnerError(
            "this runner takes no changes by hand".to_string(),
        ))
    }
    /// Start a pre-ship check of a commit an agent is about to ship
    /// ([`PreshipRequest`]); the job. A runner that doesn't know the call
    /// refuses it.
    async fn preship_start(&self, request: &PreshipRequest) -> Result<PreshipJob, RunnerError> {
        let _ = request;
        Err(RunnerError(
            "this runner runs no pre-ship checks".to_string(),
        ))
    }
    /// The pre-ship job `id`; `None` when the runner has none of that
    /// name. A runner that doesn't know the call refuses it.
    async fn preship_status(&self, id: &str) -> Result<Option<PreshipJob>, RunnerError> {
        let _ = id;
        Err(RunnerError(
            "this runner runs no pre-ship checks".to_string(),
        ))
    }
}

#[async_trait::async_trait]
impl RunnerApi for QueueRunner {
    async fn start(&self, spec: &RunnerSpec) -> Result<RunnerPage, RunnerError> {
        if spec != &self.spec {
            return Err(RunnerError(format!(
                "a runner for {} runs here",
                self.spec.repo.display()
            )));
        }
        Ok(self.page(0).await)
    }

    async fn enqueue(&self, request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError> {
        Self::enqueue(self, request.request.clone())
            .await
            .map_err(|e| RunnerError(e.to_string()))
    }

    async fn page(&self, finished: usize) -> Result<RunnerPage, RunnerError> {
        Ok(Self::page(self, finished).await)
    }

    async fn act(&self, request: &ActRequest) -> Result<ActAnswer, RunnerError> {
        self.act_for_hub(request).await
    }

    async fn drain(&self, hold: std::time::Duration) -> Result<bool, RunnerError> {
        Ok(self.queue.drain_for(hold))
    }

    async fn preship_start(&self, request: &PreshipRequest) -> Result<PreshipJob, RunnerError> {
        Ok(Self::preship_start(self, request.clone()))
    }

    async fn preship_status(&self, id: &str) -> Result<Option<PreshipJob>, RunnerError> {
        Ok(self.preship_job(id))
    }

    async fn live(&self) -> Result<tokio::sync::mpsc::Receiver<crate::LiveEvent>, RunnerError> {
        Ok(crate::live::forward(self.queue.feed()))
    }

    async fn log(
        &self,
        query: &crate::live::LogQuery,
    ) -> Result<Option<crate::live::LogChunk>, RunnerError> {
        let mut query = query.clone();
        if let Some((branch, head)) = &query.entry {
            let entries = self.queue.entries().await;
            let ours = entries
                .into_iter()
                .find(|entry| &entry.branch == branch && &entry.head == head);
            if let Some(ours) = ours {
                query.id = ours.id;
            }
        }
        Ok(self.queue.run_logs().read(&query).await)
    }

    async fn handoff(&self, entries: Vec<MergeEntry>) -> Result<usize, RunnerError> {
        self.queue
            .import(entries)
            .await
            .map_err(|e| RunnerError(e.to_string()))
    }

    async fn release_if_drained(&self) -> Result<RunnerPage, RunnerError> {
        let _reservation = self
            .queue
            .reserve_drained()
            .ok_or_else(|| RunnerError("runner not idle and drained".to_string()))?;
        if self
            .page(0)
            .await
            .entries
            .iter()
            .any(|e| e.status == crate::MergeStatus::Running)
        {
            return Err(RunnerError("runner has a running entry".into()));
        }
        RunnerApi::release(self).await
    }

    async fn release(&self) -> Result<RunnerPage, RunnerError> {
        Self::release(self)
            .await
            .map_err(|e| RunnerError(e.to_string()))?;
        Ok(Self::page(self, RELEASE_PAGE).await)
    }
}
