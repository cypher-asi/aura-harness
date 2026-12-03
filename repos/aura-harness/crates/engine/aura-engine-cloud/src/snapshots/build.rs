//! One snapshot build: a builder machine is made (or one a closed hub
//! left mid-build is resumed), set up step by step, saved as the snapshot
//! once its node runs, and destroyed.

use crate::exec_errors::is_not_up_yet;
use crate::machine_up::await_up;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use aura_core_protocol::cloud::{SnapshotOrigin, NODE_PROTOCOL};
use aura_core_types::{VmEvent, VmPayload};

use super::binary::printed_protocol;
use super::build_watch::BuildWatch;
use super::resume::Busy;
use super::{
    cloud_binary_path, SnapshotBuilder, BUILDER_TTL_SECS, CHECK_BINARY, CHECK_PROTOCOL,
    SHORT_STEP_TIMEOUT, SNAPSHOT_MANIFEST, START_NODE, STEP_TIMEOUT, STOP_NODE,
};
use crate::boot::{human_bytes, BootReporter, BootStage};
use crate::boxd::{upload_timeout, CREATE_TIMEOUT};
use crate::error::{CloudError, CloudResult};
use crate::machine_env::MachineEnv;
use crate::names::{self, LABEL_INSTALL, LABEL_PROJECT, LABEL_ROLE, ROLE_BUILDER};
use crate::provider::{MachineInfo, MachineOrigin, NewMachine};

/// Longest command shown on a waiting line, in characters.
const MAX_WAIT_COMMAND_CHARS: usize = 80;

pub(super) enum Step {
    Upload {
        path: String,
        bytes: Vec<u8>,
    },
    Run {
        command: String,
        timeout: Duration,
    },
    /// The project's build: a [`Step::Run`] whose waiting line says how
    /// far cargo has got.
    Build {
        command: String,
        timeout: Duration,
        watch: BuildWatch,
    },
    /// [`CHECK_BINARY`], failing as [`CloudError::BinaryDoesNotRun`], then
    /// [`CHECK_PROTOCOL`], failing as [`CloudError::StaleBinary`].
    CheckBinary {
        /// The local file the installed binary was uploaded from.
        source: PathBuf,
    },
}

impl Step {
    /// What the step does, for the log.
    fn what(&self) -> String {
        match self {
            Self::Upload { path, bytes } => {
                format!("upload {path} ({})", human_bytes(bytes.len() as u64))
            }
            Self::Run { command, .. } | Self::Build { command, .. } => shown_command(command),
            Self::CheckBinary { .. } => "check the uploaded aura starts".into(),
        }
    }
}

/// One snapshot to build: what its builder is made from, what runs on
/// it, and where the outcome is recorded.
pub(super) struct Build<'a> {
    /// The snapshot to save.
    pub(super) snapshot: &'a str,
    /// What the builder machine is made from.
    pub(super) origin: MachineOrigin,
    /// A builder made from `origin` that a closed hub left mid-build,
    /// built on instead of a new one ([`super::resume`]).
    pub(super) resume: Option<MachineInfo>,
    /// Setup commands, run before `steps`.
    pub(super) packages: Vec<String>,
    pub(super) steps: Vec<Step>,
    /// What the snapshot says it holds.
    pub(super) manifest: &'a SnapshotOrigin,
    /// The project it is for, labelled on the builder.
    pub(super) project: Option<&'a str>,
    /// The ledger agent the outcome is recorded on.
    pub(super) ledger: &'a str,
}

/// A snapshot a build saved.
pub(super) struct Built {
    /// Its boxd version.
    pub(super) version: u64,
    /// The crates its [`Step::Build`] compiled.
    pub(super) crates: u64,
}

impl SnapshotBuilder {
    /// Make a builder (or resume the one `build` names), run `build`'s
    /// packages and steps on it, save it as the snapshot and destroy it,
    /// recording the outcome on the build's ledger.
    pub(super) async fn build(&self, build: Build<'_>, boot: &BootReporter) -> CloudResult<Built> {
        let Build {
            snapshot,
            origin,
            resume,
            packages,
            steps,
            manifest,
            project,
            ledger,
        } = build;
        let (machine, _busy) = match resume {
            Some(left) => (self.resume_builder(left, boot).await?, None),
            None => {
                let spec = self.builder_spec(snapshot, project);
                let busy = Busy::mark(&self.busy, &spec.name);
                let made = self.create_builder(&spec, &origin, snapshot, boot).await?;
                (made, busy)
            }
        };
        let mut all = packages
            .into_iter()
            .map(|command| Step::Run {
                command,
                timeout: STEP_TIMEOUT,
            })
            .collect::<Vec<_>>();
        all.extend(steps);
        let outcome = self
            .run_build(&machine.name, all, manifest, snapshot, boot)
            .await;
        if let Err(err) = self.provider.destroy(&machine.name).await {
            tracing::warn!(builder = %machine.name, error = %err, "could not destroy a snapshot builder; its delete-after will");
        }
        let (event, reason) = match &outcome {
            Ok(_) => (VmEvent::SnapshotSaved, manifest.commit.clone()),
            Err(err) => (VmEvent::Error, Some(err.to_string())),
        };
        self.ledger.record(
            ledger,
            &VmPayload {
                snapshot: Some(snapshot.to_string()),
                reason,
                ..VmPayload::new(event, machine.id, machine.name)
            },
        );
        outcome
    }

    /// The builder machine for `snapshot`, labelled as this install's
    /// builder (for `project`), deleting itself after
    /// [`BUILDER_TTL_SECS`].
    fn builder_spec(&self, snapshot: &str, project: Option<&str>) -> NewMachine {
        let nonce = &uuid::Uuid::new_v4().simple().to_string()[..6];
        let mut labels = BTreeMap::new();
        labels.insert(LABEL_INSTALL.to_string(), self.install.clone());
        labels.insert(LABEL_ROLE.to_string(), ROLE_BUILDER.to_string());
        if let Some(project) = project {
            labels.insert(LABEL_PROJECT.to_string(), project.to_string());
        }
        NewMachine {
            name: names::builder_name(snapshot, nonce),
            size: self.size,
            isolated: self.isolated,
            labels,
            env: MachineEnv::for_agent(self.size.vcpu()).into_map(),
            // boxd runs first-boot packages as root in the background;
            // the setup runs as steps instead, in order, as the user.
            packages: Vec::new(),
            networks: Vec::new(),
            delete_after_secs: Some(BUILDER_TTL_SECS),
            secrets: Vec::new(),
        }
    }

    /// Create the builder `spec` from `origin`, showing it on `boot`.
    async fn create_builder(
        &self,
        spec: &NewMachine,
        origin: &MachineOrigin,
        snapshot: &str,
        boot: &BootReporter,
    ) -> CloudResult<MachineInfo> {
        tracing::info!(snapshot, builder = %spec.name, "building cloud snapshot");
        boot.log(
            BootStage::Snapshot,
            false,
            format!("creating builder machine {}", spec.name),
        );
        let machine = boot
            .wait(
                BootStage::Snapshot,
                format!("boxd is creating builder machine {}", spec.name),
                Some(CREATE_TIMEOUT),
                self.provider.create(spec, origin),
            )
            .await?;
        boot.fact(
            "builder",
            format!(
                "{} ({} vCPU, {})",
                machine.name,
                machine.vcpu,
                human_bytes(machine.memory_bytes)
            ),
        );
        if let Err(err) = await_up(
            self.provider.as_ref(),
            &machine.name,
            BootStage::Snapshot,
            boot,
        )
        .await
        {
            if let Err(gone) = self.provider.destroy(&machine.name).await {
                tracing::warn!(builder = %machine.name, error = %gone, "could not destroy a builder that never came up");
            }
            return Err(err);
        }
        Ok(machine)
    }

    async fn run_build(
        &self,
        builder: &str,
        steps: Vec<Step>,
        manifest: &SnapshotOrigin,
        snapshot: &str,
        boot: &BootReporter,
    ) -> CloudResult<Built> {
        let all = self.framed(steps, manifest)?;
        let total = all.len() as u64;
        let mut crates = 0;
        for (done, step) in (0..).zip(all) {
            boot.progress(BootStage::Snapshot, done, total);
            let what = step.what();
            tracing::info!(snapshot, builder, step = done + 1, of = total, %what, "snapshot build step started");
            let started = Instant::now();
            let ran = self.run_step(builder, step, boot).await;
            log_step_end((snapshot, builder, done + 1), started, &ran);
            crates += ran?;
        }
        boot.progress(BootStage::Snapshot, total, total);
        let version = self.save(builder, snapshot, boot).await?;
        Ok(Built { version, crates })
    }

    /// `steps` between what every builder runs: the image's first boot
    /// and the machine env before them, the snapshot manifest and a
    /// fresh node after.
    fn framed(&self, steps: Vec<Step>, manifest: &SnapshotOrigin) -> CloudResult<Vec<Step>> {
        let env = MachineEnv::for_agent(self.size.vcpu());
        let manifest_json =
            serde_json::to_vec_pretty(manifest).map_err(|err| CloudError::InvalidResponse {
                op: "snapshot manifest",
                message: err.to_string(),
            })?;
        let mut all = vec![
            // Wait for the image's own first boot, then lay down the
            // machine env.
            Step::Run {
                command: "command -v cloud-init >/dev/null 2>&1 && cloud-init status --wait >/dev/null 2>&1; true".into(),
                timeout: STEP_TIMEOUT,
            },
            Step::Upload {
                path: "/tmp/machine.env".into(),
                bytes: env.as_exports().replace("export ", "").into_bytes(),
            },
            Step::Run {
                command: "sudo mkdir -p /etc/aura && sudo mv /tmp/machine.env /etc/aura/machine.env".into(),
                timeout: SHORT_STEP_TIMEOUT,
            },
        ];
        all.extend(steps);
        all.push(Step::Upload {
            path: "/tmp/snapshot.json".into(),
            bytes: manifest_json,
        });
        all.push(Step::Run {
            command: format!("sudo mv /tmp/snapshot.json {SNAPSHOT_MANIFEST}"),
            timeout: SHORT_STEP_TIMEOUT,
        });
        all.push(Step::Run {
            command: format!("{STOP_NODE}; {START_NODE}"),
            timeout: SHORT_STEP_TIMEOUT,
        });
        Ok(all)
    }

    /// Run `step` on `builder`. Returns the crates it compiled.
    async fn run_step(&self, builder: &str, step: Step, boot: &BootReporter) -> CloudResult<u64> {
        match step {
            Step::Upload { path, bytes } => {
                self.upload_step(builder, &path, bytes, boot).await?;
            }
            Step::Run { command, timeout } => {
                self.run_command(builder, (command, timeout), None, boot)
                    .await?;
            }
            Step::Build {
                command,
                timeout,
                watch,
            } => {
                return self
                    .run_command(builder, (command, timeout), Some(watch), boot)
                    .await;
            }
            Step::CheckBinary { source } => self.check_binary(builder, &source, boot).await?,
        }
        Ok(0)
    }

    async fn upload_step(
        &self,
        builder: &str,
        path: &str,
        bytes: Vec<u8>,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        let size = human_bytes(bytes.len() as u64);
        let limit = upload_timeout(bytes.len() as u64);
        boot.log(
            BootStage::Snapshot,
            false,
            format!("upload {path} ({size})"),
        );
        boot.wait(
            BootStage::Snapshot,
            format!("uploading {path} ({size}) to {builder}"),
            Some(limit),
            self.provider
                .upload_reported(builder, path, bytes, &mut |sent, total| {
                    boot.waiting(
                        BootStage::Snapshot,
                        uploading(path, sent, total, builder),
                        Some(limit),
                    );
                }),
        )
        .await?;
        Ok(())
    }

    /// Run `command` on `builder` with the machine env, its output on
    /// `boot` and, with a `watch`, its waiting line following cargo.
    /// Returns the crates the watch saw compiled.
    async fn run_command(
        &self,
        builder: &str,
        (command, timeout): (String, Duration),
        mut watch: Option<BuildWatch>,
        boot: &BootReporter,
    ) -> CloudResult<u64> {
        boot.log(BootStage::Snapshot, false, format!("$ {command}"));
        let wrapped = format!(
            "set -a; [ -f /etc/aura/machine.env ] && . /etc/aura/machine.env; set +a; {command}"
        );
        let mut lines = boot.output(BootStage::Snapshot);
        let mut seen = |line: &str| {
            if let Some(what) = watch.as_mut().and_then(|watch| watch.see(line, builder)) {
                boot.waiting(BootStage::Snapshot, what, Some(timeout));
            }
        };
        let mut tries = 0;
        let output = loop {
            let ran = boot
                .wait(
                    BootStage::Snapshot,
                    step_waits_on(&command, builder),
                    Some(timeout),
                    self.provider.exec_streaming(
                        builder,
                        &wrapped,
                        None,
                        timeout,
                        &mut |stderr, bytes| lines.chunk_seen(stderr, bytes, &mut seen),
                    ),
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
        if output.success() {
            Ok(watch.map_or(0, |watch| watch.compiled()))
        } else {
            Err(CloudError::ExecFailed {
                machine: builder.to_string(),
                command,
                exit_code: output.exit_code,
                stderr: output.stderr_summary(800),
            })
        }
    }

    async fn check_binary(
        &self,
        builder: &str,
        source: &Path,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        let output = boot
            .wait(
                BootStage::Snapshot,
                format!("checking aura starts on {builder}"),
                Some(SHORT_STEP_TIMEOUT),
                self.provider
                    .exec(builder, CHECK_BINARY, None, SHORT_STEP_TIMEOUT),
            )
            .await?;
        if !output.success() {
            return Err(CloudError::BinaryDoesNotRun {
                machine: builder.to_string(),
                exit_code: output.exit_code,
                stderr: output.stderr_summary(800),
            });
        }
        self.check_protocol(builder, source, boot).await
    }

    /// [`CloudError::StaleBinary`] when the binary on `builder`, uploaded
    /// from `source`, speaks an older node protocol than this hub.
    async fn check_protocol(
        &self,
        builder: &str,
        source: &Path,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        let output = boot
            .wait(
                BootStage::Snapshot,
                format!("checking aura's node protocol on {builder}"),
                Some(SHORT_STEP_TIMEOUT),
                self.provider
                    .exec(builder, CHECK_PROTOCOL, None, SHORT_STEP_TIMEOUT),
            )
            .await?;
        let has = printed_protocol(&output);
        if has >= NODE_PROTOCOL {
            return Ok(());
        }
        Err(CloudError::StaleBinary {
            path: source.to_path_buf(),
            has,
            needs: NODE_PROTOCOL,
            install_to: cloud_binary_path(&self.home),
        })
    }
}

/// Log how `step` of `snapshot`'s build on `builder`, begun at `started`,
/// ended: with the crates it compiled, when it compiled any.
fn log_step_end(
    (snapshot, builder, step): (&str, &str, u64),
    started: Instant,
    ran: &CloudResult<u64>,
) {
    let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match ran {
        Ok(0) => tracing::info!(snapshot, builder, step, ms, "snapshot build step done"),
        Ok(crates) => {
            tracing::info!(
                snapshot,
                builder,
                step,
                ms,
                crates,
                "snapshot build step done"
            );
        }
        Err(err) => {
            tracing::warn!(snapshot, builder, step, ms, error = %err, "snapshot build step failed");
        }
    }
}

/// An upload's waiting line: `uploading /tmp/aura (40 MiB of 140 MiB) to b1`.
#[must_use]
pub fn uploading(path: &str, sent: u64, total: u64, machine: &str) -> String {
    if sent >= total {
        return format!(
            "uploading {path} ({}) to {machine}: sent, waiting for boxd to write it",
            human_bytes(total)
        );
    }
    format!(
        "uploading {path} ({} of {}) to {machine}",
        human_bytes(sent),
        human_bytes(total)
    )
}

/// What a build step waits on, as shown: the image's first boot by name
/// (its output goes nowhere, so this line is all a boot shows of it),
/// any other command cut short.
pub(super) fn step_waits_on(command: &str, builder: &str) -> String {
    if command.contains("cloud-init status --wait") {
        return format!("waiting for {builder}'s first boot (cloud-init)");
    }
    format!("{} on {builder}", shown_command(command))
}

/// `command` as a waiting line shows it: on one line, cut short, quoted.
pub(super) fn shown_command(command: &str) -> String {
    let one_line = command.split_whitespace().collect::<Vec<_>>().join(" ");
    let shown = if one_line.chars().count() > MAX_WAIT_COMMAND_CHARS {
        let mut cut: String = one_line.chars().take(MAX_WAIT_COMMAND_CHARS - 1).collect();
        cut.push('…');
        cut
    } else {
        one_line
    };
    format!("`{shown}`")
}
