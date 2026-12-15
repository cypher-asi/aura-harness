//! The steps that put the build on the hub's machine: start the setup job
//! ([`CloudHubs::start_build`]) and wait for it ([`CloudHubs::await_build`]).
//!
//! The build is the one the caller's desktop gives its machines, fetched
//! by the hub's machine from its holder as a member fetches it.

use super::boxd::VmStatus;
use super::making::{BuildNamed, Making, Step};
use super::steps::{Flow, StepError};
use super::{scripts, CloudBuildSource, CloudHubs};

type StepResult = Result<Flow, StepError>;

impl CloudHubs {
    /// Start the setup job for `build` on the hub's machine, waking its
    /// holder first when it sleeps.
    pub(super) async fn start_build(
        &self,
        making: &mut Making,
        build: &CloudBuildSource,
    ) -> StepResult {
        making.take_build(&BuildNamed::of(build));
        let holder = self.holder_vm(&build.holder).await?;
        match holder.status {
            VmStatus::Running => {}
            VmStatus::Stopped => {
                self.boxd.start(&holder.name).await?;
                return Ok(Flow::Wait);
            }
            VmStatus::Starting | VmStatus::Other(_) => return Ok(Flow::Wait),
        }
        if holder.domain.is_empty() {
            return Err(StepError::Transient(format!(
                "the build's holder {} has no domain yet",
                holder.name
            )));
        }
        let url = scripts::packed_url(&holder.domain, &build.build);
        let job = scripts::setup_job(&url, &build.build, &build.sha256).ok_or_else(|| {
            StepError::Fatal("the build's address, id or sha256 isn't plain".to_string())
        })?;
        let stdin = Some(scripts::capability_stdin(&build.capability));
        self.run_ok(&making.machine, &job, stdin, "starting the hub's setup")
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
                "installing the hub's build and service exited with {code}: {log}"
            ))),
            scripts::JobStatus::Lost => Ok(Flow::Back(Step::Build)),
        }
    }
}
