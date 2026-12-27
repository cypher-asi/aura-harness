//! One desktop console follows a queue switch across the service, the
//! ownership checks and the runner connection. Never keep a reporter on
//! the hook or on a background worker shared by several channels.
use super::RunnerHook;
use aura_engine_cloud::{boot::BootStep, BootReporter, BootStage};
use std::time::Duration;

pub(in crate::event_loop::factory) struct Progress {
    step: Option<BootStep>,
    deferred: bool,
}

impl Progress {
    pub(in crate::event_loop::factory) fn new(boot: &BootReporter) -> Self {
        // A reconnect goes straight from check to attach. A new runner
        // adds the required intermediate stages as the owner is resolved.
        let step = boot.is_active().then(|| {
            let step = boot.step(BootStage::CheckPlacement);
            step.waiting("Checking the merge queue and its owner", None);
            step
        });
        Self {
            step,
            deferred: false,
        }
    }

    pub(in crate::event_loop::factory) fn step(&mut self, stage: BootStage, text: &'static str) {
        if let Some(step) = &mut self.step {
            if stage == BootStage::Create {
                step.plan(&[
                    BootStage::Create,
                    BootStage::QueueTransfer,
                    BootStage::Readiness,
                ]);
            } else if stage == BootStage::Readiness {
                step.plan(&[BootStage::Readiness]);
            }
            step.advance(stage);
            step.waiting(text, None);
        }
    }

    pub(in crate::event_loop::factory) fn waiting(
        &self,
        text: &'static str,
        limit: Option<Duration>,
    ) {
        if let Some(step) = &self.step {
            step.waiting(text, limit);
        }
    }

    pub(in crate::event_loop::factory) fn active(&self) -> bool {
        self.step.as_ref().is_some_and(BootStep::active)
    }

    pub(in crate::event_loop::factory) fn finish(
        self,
        result: Result<String, String>,
    ) -> Result<String, String> {
        let Some(step) = self.step else {
            return result;
        };
        let result = result
            .map(|text| crate::app_log::mask_message(&text))
            .map_err(|why| crate::app_log::mask_message(&why));
        match &result {
            Ok(_) if self.deferred => {
                step.skip("Verification continues in the background");
                // Git ownership moved, but this console cannot confirm a ready VM.
                return Err("Cloud runner verification is still pending. Aura will keep checking in the background.".into());
            }
            Ok(_) => step.finish(),
            Err(why) => step.fail(why.clone()),
        }
        result
    }
}

impl RunnerHook {
    // Observe the existing retry only after the switch has released its
    // locks and local drain. Never probe, claim, stage or transfer here.
    pub(in crate::event_loop::factory) async fn wait_for_attachment(
        &self,
        progress: &mut Progress,
        result: Result<String, String>,
    ) -> Result<String, String> {
        if !progress.active() || result.is_err() || !self.awaiting_verification() {
            return result;
        }
        let limit = Duration::from_secs(12);
        progress.waiting(
            "Waiting for the cloud runner to confirm ownership",
            Some(limit),
        );
        let verified = tokio::time::timeout(limit, async {
            while self.awaiting_verification() {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            self.link.read().await.is_some()
        })
        .await;
        if matches!(verified, Ok(true)) {
            return Ok("Cloud runner connected.".into());
        }
        progress.deferred = true;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_engine_cloud::{BootEvent, StageState};

    #[test]
    fn existing_runner_skips_provisioning_and_credentials_never_reach_the_console() {
        let (boot, mut events) = BootReporter::channel();
        let mut progress = Progress::new(&boot);
        drop(boot);
        progress.step(BootStage::Readiness, "Verifying the existing cloud runner");
        let error = progress
            .finish(Err(
                "Git failed at https://user:private-key@example.invalid/repo".into(),
            ))
            .unwrap_err();
        assert!(error.contains("[redacted]"));
        assert!(!error.contains("private-key"));
        let mut stages = Vec::new();
        let mut failure = None;
        while let Ok(event) = events.try_recv() {
            assert!(!format!("{event:?}").contains("private-key"));
            match event {
                BootEvent::Stage {
                    stage,
                    state: StageState::Started,
                } => stages.push(stage),
                BootEvent::Stage {
                    stage,
                    state: StageState::Failed(why),
                } => failure = Some((stage, why)),
                _ => {}
            }
        }
        assert_eq!(stages, [BootStage::CheckPlacement, BootStage::Readiness]);
        assert_eq!(failure, Some((BootStage::Readiness, error)));
        assert!(events.is_closed());
    }
}
