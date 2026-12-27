//! The same lifetime for a step run as a future and one driven by
//! several callbacks, such as queue handoff or a hub installer.
use super::{ms_of, BootEvent, BootReporter, BootStage, Duration, Instant, StageState};

/// A step returned by [`BootReporter::step`].
pub struct BootStep {
    pub(super) boot: BootReporter,
    pub(super) stage: BootStage,
    pub(super) started: Instant,
    pub(super) closed: bool,
}

impl BootStep {
    /// Whether a console is following this work.
    #[must_use]
    pub fn active(&self) -> bool {
        self.boot.is_active()
    }

    /// Describe the operation currently in flight.
    pub fn waiting(&self, text: impl Into<String>, limit: Option<Duration>) {
        self.boot.waiting(self.stage, text, limit);
    }

    /// Report the remaining steps once the branch of the boot is known.
    pub fn plan(&self, stages: &[BootStage]) {
        self.boot.plan(stages);
    }

    /// Finish this step and begin the next, in order.
    pub fn advance(&mut self, stage: BootStage) {
        self.finish_current();
        *self = self.boot.step(stage);
    }

    fn finish_current(&mut self) {
        self.closed = true;
        self.boot.finish(self.stage, ms_of(self.started.elapsed()));
    }

    /// Finish successfully.
    pub fn finish(mut self) {
        self.finish_current();
    }

    /// No more work was required for this step.
    pub fn skip(mut self, why: impl Into<String>) {
        self.closed = true;
        self.boot.skip(self.stage, why);
    }

    /// Finish with a user-facing reason.
    pub fn fail(mut self, why: String) {
        self.closed = true;
        tracing::warn!(stage = self.stage.key(), ms = ms_of(self.started.elapsed()), error = %why, "boot stage failed");
        self.failed(why);
    }

    fn failed(&self, why: String) {
        self.boot.send(BootEvent::Stage {
            stage: self.stage,
            state: StageState::Failed(why),
        });
    }
}

impl Drop for BootStep {
    fn drop(&mut self) {
        if !self.closed {
            tracing::info!(
                stage = self.stage.key(),
                ms = ms_of(self.started.elapsed()),
                "boot stage interrupted"
            );
            self.failed("Interrupted before completion".into());
        }
    }
}
