//! Putting the cloud build on the hub's machine: the build the device
//! adopted from the build provider (or the runner's cache), fetched by
//! `HUB1` from the machine that holds it, never uploaded from the
//! device.
//!
//! ## Invariants
//!
//! - `HUB1` runs only a build whose sha256 is the one the device's
//!   adopted record names: the fetch checks it before anything is
//!   installed, and an installed build with that sha256 is kept as is.
//! - The capability that opens the build reaches `HUB1` only on the
//!   fetch's stdin.
//! - The build must start (`--help`) before it replaces what is
//!   installed ([`INSTALL_BINARY`]).

use std::time::Duration;

use super::{provider, run_step, ActivationError};
use crate::boot::{BootReporter, BootStage};
use crate::build_cache::fetch::{fetch_script, fetch_stdin, outcome};
use crate::build_cache::{is_sha256, CachedBuild};
use crate::fleet::INSTALL_BINARY;
use crate::machine_up;
use crate::provider::{MachineInfo, VmProvider};

/// Longest the fetch may run on `HUB1`.
const FETCH_TIMEOUT: Duration = Duration::from_secs(90);
/// Longest the installed build's check may run.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);

/// The command that exits 0 when the installed aura's sha256 is
/// `sha256`; `None` when `sha256` isn't one.
#[must_use]
pub fn installed_build_script(sha256: &str) -> Option<String> {
    is_sha256(sha256).then(|| {
        format!("echo '{sha256}  /usr/local/bin/aura' | sha256sum -c --status >/dev/null 2>&1")
    })
}

/// Put `build` on the hub's `machine` with the device's key; whether it
/// was installed now (`false`: it was there already).
///
/// # Errors
///
/// [`ActivationError::Build`] when the build's holder is gone, the fetch
/// misses or its sha256 is wrong, or the install fails.
pub async fn put_hub_build(
    device: &dyn VmProvider,
    machine: &str,
    build: &CachedBuild,
) -> Result<bool, ActivationError> {
    let fail = |reason: String| ActivationError::Build {
        machine: machine.to_string(),
        reason,
    };
    let check = installed_build_script(&build.sha256).ok_or_else(|| {
        fail(format!(
            "the adopted build's sha256 `{}` isn't one",
            build.sha256
        ))
    })?;
    let installed = device
        .exec(machine, &check, None, CHECK_TIMEOUT)
        .await
        .map_err(provider(machine, "Exec"))?;
    if installed.success() {
        return Ok(false);
    }
    let holder = awake_holder(device, machine, &build.runner).await?;
    let script = fetch_script(&holder.url(), &build.build, &build.sha256)
        .ok_or_else(|| fail(format!("{} has no address a fetch can use", holder.name)))?;
    let fetched = device
        .exec(
            machine,
            &script,
            Some(fetch_stdin(&build.capability)),
            FETCH_TIMEOUT,
        )
        .await
        .map_err(provider(machine, "Exec"))?;
    let stderr = String::from_utf8_lossy(&fetched.stderr);
    outcome(fetched.exit_code, &fetched.stdout_text(), &stderr).map_err(|miss| {
        fail(format!(
            "fetching aura {} from {}: {miss}",
            build.build, holder.name
        ))
    })?;
    run_step(
        device,
        machine,
        "installing the cloud build",
        INSTALL_BINARY,
        None,
    )
    .await?;
    Ok(true)
}

/// The machine holding the build, woken when it sleeps.
async fn awake_holder(
    device: &dyn VmProvider,
    machine: &str,
    holder: &str,
) -> Result<MachineInfo, ActivationError> {
    let gone = || ActivationError::Build {
        machine: machine.to_string(),
        reason: format!(
            "{holder}, which holds the adopted cloud build, is gone; start Aura with \
             cloud builds on so it adopts one again"
        ),
    };
    let info = device
        .get(holder)
        .await
        .map_err(provider(holder, "GetVm"))?
        .ok_or_else(gone)?;
    if !info.status.is_asleep() {
        return Ok(info);
    }
    device
        .wake(holder)
        .await
        .map_err(provider(holder, "WakeVm"))?;
    machine_up::await_up(device, holder, BootStage::Wake, &BootReporter::none())
        .await
        .map_err(provider(holder, "GetVm"))?;
    device
        .get(holder)
        .await
        .map_err(provider(holder, "GetVm"))?
        .ok_or_else(gone)
}
