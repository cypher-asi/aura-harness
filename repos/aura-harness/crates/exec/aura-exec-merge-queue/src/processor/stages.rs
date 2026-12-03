//! Saving the step a run is on as the integrator reaches it
//! ([`crate::progress`]), so the QUEUE tab and the runner's page show it
//! while the run goes on.
//!
//! A step that can't be saved is logged and the run goes on: the step
//! is what the tab shows, never what the queue decides by.

use super::{MergeQueue, Processor, QueueEvent};
use crate::progress::Stage;
use chrono::Utc;
use std::future::Future;

impl MergeQueue {
    /// Move the running entries on to `stage`
    /// ([`crate::QueueState::mark_stage`]) and announce it when any moved.
    async fn mark_stage(&self, stage: Stage) {
        match self
            .change(move |state| state.mark_stage(stage, Utc::now()))
            .await
        {
            Ok(true) => self.announce(QueueEvent::Changed),
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(%error, stage = stage.key(), "Could not save a merge's step");
            }
        }
    }
}

impl Processor {
    /// Run `work`, a run of the claimed entries, saving each step the
    /// integrator says it reached while it runs; one said as the run
    /// ended is saved too, so the run's last step is timed.
    pub(super) async fn marking_stages<F: Future>(&self, work: F) -> F::Output {
        let queue = &self.queue;
        let Some(mut stages) = queue.inner.integrator.stages() else {
            return work.await;
        };
        // The step the last run ended on is not this run's.
        stages.borrow_and_update();
        tokio::pin!(work);
        let out = loop {
            tokio::select! {
                biased;
                out = &mut work => break out,
                changed = stages.changed() => {
                    if changed.is_err() {
                        break work.await;
                    }
                    let stage = *stages.borrow_and_update();
                    if let Some(stage) = stage {
                        queue.mark_stage(stage).await;
                    }
                }
            }
        };
        if stages.has_changed().unwrap_or(false) {
            let stage = *stages.borrow_and_update();
            if let Some(stage) = stage {
                queue.mark_stage(stage).await;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{open, request};
    use crate::entry::{MergeEntry, MergeStatus};
    use crate::integrate::Integrator;
    use crate::progress::Stage;
    use crate::state::RunOutcome;
    use std::sync::Arc;
    use tokio::sync::{watch, Notify};

    /// Says it builds, waits to be let go, then says it lands and lands.
    struct Steps {
        stage: watch::Sender<Option<Stage>>,
        go: Notify,
    }

    #[async_trait::async_trait]
    impl Integrator for Steps {
        async fn integrate(&self, entry: &MergeEntry) -> RunOutcome {
            self.stage.send_replace(Some(Stage::Building));
            self.go.notified().await;
            self.stage.send_replace(Some(Stage::Landing));
            RunOutcome::Merged {
                merged: format!("m-{}", entry.branch),
                note: "landed".to_string(),
                pr: None,
            }
        }

        fn stages(&self) -> Option<watch::Receiver<Option<Stage>>> {
            Some(self.stage.subscribe())
        }
    }

    #[tokio::test]
    async fn the_queue_file_shows_the_step_a_run_is_on_and_keeps_its_steps() {
        let dir = tempfile::tempdir().unwrap();
        let steps = Arc::new(Steps {
            // A step left from an earlier run, which this one ignores.
            stage: watch::channel(Some(Stage::Testing)).0,
            go: Notify::new(),
        });
        let queue = open(dir.path(), Arc::clone(&steps) as Arc<dyn Integrator>).await;
        queue.enqueue(request("aura/a")).await.unwrap();
        let mut events = queue.subscribe();
        let processor = queue.processor().await.unwrap().unwrap();
        let run = tokio::spawn(async move { processor.process_next().await });

        let building = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let _ = events.recv().await;
                let entries = queue.entries().await;
                if let Some(mark) = entries[0].stage {
                    break (entries[0].status, mark.stage);
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(building, (MergeStatus::Running, Stage::Building));

        steps.go.notify_one();
        let finished = run.await.unwrap().unwrap().unwrap();
        assert_eq!(finished.status, MergeStatus::Merged);
        assert_eq!(finished.stage, None);
        let kept: Vec<Stage> = finished.stages.iter().map(|time| time.stage).collect();
        assert_eq!(kept, [Stage::Building, Stage::Landing]);
    }
}
