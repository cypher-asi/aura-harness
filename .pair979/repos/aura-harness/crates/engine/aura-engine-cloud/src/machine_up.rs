//! Waiting for a machine boxd just made to come up.
//!
//! boxd answers `CreateVm` while a machine is still `pending`. A command
//! sent to it then makes boxd try to wake it, and that gives up after a
//! few seconds (`wake timed out: VM … still pending`): a fresh builder's
//! first step failed that way and was taken for a project that doesn't
//! build. So a new machine is waited for, its state read every
//! [`POLL`], until it runs, for up to [`UP_TIMEOUT`], the wait shown on
//! the boot console. A builder's command boxd turns away as the machine
//! not being up yet waits for it and is tried again
//! ([`crate::exec_errors::is_not_up_yet`]).
//!
//! boxd can also answer a machine it has just made as not found, for a
//! while: such reads are waited through, up to [`MISSING_READS`] of them,
//! rather than taking the machine for gone (destroying it then misses it
//! too, and it is left behind).

use std::time::{Duration, Instant};

use crate::boot::{BootReporter, BootStage};
use crate::error::{CloudError, CloudResult};
use crate::provider::{MachineStatus, VmProvider};

/// How often a new machine's state is read.
#[cfg(not(test))]
const POLL: Duration = Duration::from_secs(2);
#[cfg(test)]
const POLL: Duration = Duration::from_millis(1);

/// Longest a new machine may stay pending: past it, it failed to come up.
pub const UP_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// How many reads of a new machine boxd may answer as not found before
/// it counts as gone: a minute's worth.
const MISSING_READS: u32 = 30;

/// Wait until `machine` runs, showing the wait on `boot` as `stage`.
/// A machine boxd lists in another settled state (standby, hibernated)
/// counts as up: a command wakes it.
///
/// # Errors
///
/// When it is gone (not found past [`MISSING_READS`] reads), errors, or
/// stays pending past [`UP_TIMEOUT`].
pub async fn await_up(
    provider: &dyn VmProvider,
    machine: &str,
    stage: BootStage,
    boot: &BootReporter,
) -> CloudResult<()> {
    let started = Instant::now();
    let mut said = false;
    let mut missing = 0;
    loop {
        match read_status(provider, machine, &mut missing).await? {
            None | Some(MachineStatus::Creating) => {}
            Some(MachineStatus::Error) => {
                return Err(CloudError::BadState {
                    machine: machine.to_string(),
                    state: "error".into(),
                    op: "come up",
                })
            }
            Some(_) => return Ok(()),
        }
        if started.elapsed() >= UP_TIMEOUT {
            return Err(CloudError::Timeout {
                op: "machine to come up",
                after: UP_TIMEOUT,
            });
        }
        if !said {
            said = true;
            boot.log(
                stage,
                false,
                format!("{machine} is still pending; waiting for it to run"),
            );
        }
        let left = UP_TIMEOUT.saturating_sub(started.elapsed());
        boot.wait(
            stage,
            format!("boxd is bringing {machine} up (pending)"),
            Some(left),
            tokio::time::sleep(POLL),
        )
        .await;
    }
}

/// `machine`'s state; `None` while boxd answers it as not found, which
/// `missing` counts, until that has been [`MISSING_READS`] reads.
async fn read_status(
    provider: &dyn VmProvider,
    machine: &str,
    missing: &mut u32,
) -> CloudResult<Option<MachineStatus>> {
    match provider.get(machine).await? {
        Some(info) => Ok(Some(info.status)),
        None if *missing < MISSING_READS => {
            *missing += 1;
            Ok(None)
        }
        None => Err(CloudError::NotFound {
            what: "machine",
            name: machine.to_string(),
        }),
    }
}
