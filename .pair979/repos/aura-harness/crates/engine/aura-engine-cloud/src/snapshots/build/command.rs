//! Running one command on a builder, its output on the boot and, for the
//! project's build, its progress on the boot's waiting line and in
//! aura.log ([`super::progress`]).

use std::time::{Duration, Instant};

use parking_lot::Mutex;

use super::bar::PROGRESS_ENV;
use super::progress::{with_heartbeat, Watching};
use super::step_waits_on;
use crate::boot::{BootReporter, BootStage};
use crate::error::{CloudError, CloudResult};
use crate::exec_errors::is_not_up_yet;
use crate::machine_up::await_up;
use crate::snapshots::build_watch::BuildWatch;
use crate::snapshots::SnapshotBuilder;

impl SnapshotBuilder {
    /// Run `command` on `builder` with the machine env, its output on
    /// `boot` and, with a `watch`, its waiting line following cargo and
    /// its progress logged. Returns the crates the watch saw compiled.
    pub(in crate::snapshots) async fn run_command(
        &self,
        builder: &str,
        (command, timeout): (String, Duration),
        watch: Option<BuildWatch>,
        boot: &BootReporter,
    ) -> CloudResult<u64> {
        boot.log(BootStage::Snapshot, false, format!("$ {command}"));
        let bar = if watch.is_some() { PROGRESS_ENV } else { "" };
        let wrapped = format!(
            "set -a; [ -f /etc/aura/machine.env ] && . /etc/aura/machine.env; set +a; {bar}{command}"
        );
        let watching = watch.map(|watch| Mutex::new(Watching::new(watch, builder, Instant::now())));
        let mut lines = boot.output(BootStage::Snapshot);
        let mut seen = |line: &str| {
            let Some(watching) = &watching else {
                return;
            };
            let shown = watching.lock().see(line, Instant::now());
            if let Some(what) = shown {
                boot.waiting(BootStage::Snapshot, what, Some(timeout));
            }
        };
        let mut tries = 0;
        let output = loop {
            let mut on_chunk = |stderr: bool, bytes: &[u8]| {
                lines.chunk_seen(stderr, bytes, &mut seen);
                if let (Some(watching), Some(drawn)) = (&watching, lines.drawn(stderr)) {
                    watching.lock().drawn(&drawn);
                }
            };
            let exec =
                self.provider
                    .exec_streaming(builder, &wrapped, None, timeout, &mut on_chunk);
            let ran = boot
                .wait(
                    BootStage::Snapshot,
                    step_waits_on(&command, builder),
                    Some(timeout),
                    with_heartbeat(exec, watching.as_ref()),
                )
                .await;
            // boxd turned it away as the builder not up yet: wait for it.
            match ran {
                Err(err) if tries < 2 && is_not_up_yet(&err) => {
                    tries += 1;
                    await_up(self.provider.as_ref(), builder, BootStage::Snapshot, boot).await?;
                }
                ran => break ran?,
            }
        };
        lines.finish();
        let compiled = watching.map_or(0, |watching| watching.into_inner().compiled());
        outcome(&output, builder, command, compiled)
    }
}

/// The crates `compiled` when `output` of `command` on `builder` is a
/// success; its failure otherwise.
fn outcome(
    output: &crate::ExecOutput,
    builder: &str,
    command: String,
    compiled: u64,
) -> CloudResult<u64> {
    if output.success() {
        return Ok(compiled);
    }
    Err(CloudError::ExecFailed {
        machine: builder.to_string(),
        command,
        exit_code: output.exit_code,
        stderr: output.stderr_summary(800),
    })
}
