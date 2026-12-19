//! The steps that ready the release on the hub's machine: start the setup
//! job ([`CloudHubs::start_build`]) and wait for it
//! ([`CloudHubs::await_build`]).
//!
//! The machine was restored from the release CI published, so nothing is
//! downloaded: the job checks the installed binary is the release's
//! sha256 and installs the hub's unit.

use super::making::{Making, Step};
use super::steps::{Flow, StepError};
use super::{scripts, CloudHubs};

type StepResult = Result<Flow, StepError>;

impl CloudHubs {
    /// Start the setup job for the release `making` was restored from.
    pub(super) async fn start_build(&self, making: &Making) -> StepResult {
        let sha256 = making
            .sha256
            .as_deref()
            .ok_or_else(|| StepError::Fatal("the attempt names no cloud release".to_string()))?;
        let job = scripts::setup_job(sha256)
            .ok_or_else(|| StepError::Fatal("the release's sha256 isn't plain".to_string()))?;
        self.run_ok(&making.machine, &job, None, "starting the hub's setup")
            .await
    }

    /// Wait for the setup job; a job the machine lost is started again.
    pub(super) async fn await_build(&self, making: &Making) -> StepResult {
        let status = self
            .run(
                &making.machine,
                &scripts::setup_status(),
                None,
                "reading the setup",
            )
            .await?;
        match scripts::JobStatus::parse(&status.stdout_text()) {
            scripts::JobStatus::Running => Ok(Flow::Wait),
            scripts::JobStatus::Ended { code: 0, .. } => Ok(Flow::Next),
            scripts::JobStatus::Ended { code, log } => Err(StepError::Fatal(format!(
                "checking the hub's release and installing its service exited with {code}: {log}"
            ))),
            scripts::JobStatus::Lost => Ok(Flow::Back(Step::Build)),
        }
    }
}
