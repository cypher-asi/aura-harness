//! [`Boxd`]: the few boxd calls making a cloud hub needs, as aura-api
//! makes them with its key (`BOXD_API_KEY`), a `member` key of the boxd
//! account whose desktop holds the builds (C33). No key calls: boxd lets
//! no API key mint or manage keys, so a hub gets none (C34).
//!
//! The live client is [`super::grpc::GrpcBoxd`]; tests use
//! [`super::fake::FakeBoxd`].
//!
//! # Invariants
//!
//! - No key or token is ever logged, put in an error or returned.
//! - Every call has a bound: [`CALL_TIMEOUT`], [`CREATE_TIMEOUT`] or the
//!   `Exec`'s own.

use async_trait::async_trait;
use std::collections::BTreeMap;
use std::time::Duration;

/// Limit on ordinary calls.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(20);
/// Limit on creating a machine: under Vercel's 60 s for a request.
pub const CREATE_TIMEOUT: Duration = Duration::from_secs(40);

/// The `aura.role` label, and its value on a hub's machine.
pub const LABEL_ROLE: &str = "aura.role";
/// [`LABEL_ROLE`]'s value on a hub machine.
pub const ROLE_HUB: &str = "hub";
/// [`LABEL_ROLE`]'s value on a build provider (`BLD1`), which serves
/// builds to machines.
pub const ROLE_BUILD_PROVIDER: &str = "build-provider";
/// [`LABEL_ROLE`]'s value on a merge queue runner (`MRU1`), whose build
/// cache serves builds to machines.
pub const ROLE_QUEUE_RUNNER: &str = "queue-runner";
/// The label naming the aura-api user (their account's UUID) a hub is
/// for.
pub const LABEL_USER: &str = "aura.user";

/// Owner plans supported by the managed fleet.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum ManagedPlan {
    Grok,
    Claude,
    Chatgpt,
}

impl ManagedPlan {
    /// Stable identifier used by the trusted API when naming a secret.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Grok => "grok",
            Self::Chatgpt => "chatgpt",
        }
    }
}

/// Where a machine stands, as far as making a hub cares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VmStatus {
    /// Running: `Exec` reaches it.
    Running,
    /// Asleep or stopped: start it.
    Stopped,
    /// Being made or started.
    Starting,
    /// Anything else boxd says, as it says it.
    Other(String),
}

/// A machine as boxd describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vm {
    pub name: String,
    pub status: VmStatus,
    /// No in-machine boxd credential (boxd allows no way back).
    pub isolated: bool,
    /// Shared with the org, so an `org`-kind key reaches it.
    pub shared: bool,
    pub labels: BTreeMap<String, String>,
    pub region: String,
    /// The domain its boxd proxy answers at.
    pub domain: String,
}

impl Vm {
    /// Whether it carries `key=value`.
    #[must_use]
    pub fn has_label(&self, key: &str, value: &str) -> bool {
        self.labels.get(key).map(String::as_str) == Some(value)
    }
}

/// A hub machine to create: always isolated and private.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewHubVm {
    pub name: String,
    /// boxd's size name, like `2x8`.
    pub size: String,
    pub labels: BTreeMap<String, String>,
}

/// What a command run on a machine produced.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExecOut {
    pub exit_code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl ExecOut {
    /// Whether it exited 0.
    #[must_use]
    pub const fn success(&self) -> bool {
        self.exit_code == 0
    }

    /// Its stdout as text.
    #[must_use]
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    /// The end of its stderr (or stdout when stderr is empty), for an
    /// error.
    #[must_use]
    pub fn tail(&self) -> String {
        let raw = if self.stderr.is_empty() {
            &self.stdout
        } else {
            &self.stderr
        };
        let text = String::from_utf8_lossy(raw);
        let text = text.trim();
        let start = text
            .char_indices()
            .rev()
            .nth(399)
            .map_or(0, |(index, _)| index);
        text[start..].to_string()
    }
}

/// A boxd call that failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BoxdError {
    /// boxd has no such thing, or won't say to this key.
    #[error("boxd {op}: not found")]
    NotFound { op: &'static str },
    /// The key may not do this.
    #[error("boxd {op}: permission denied")]
    PermissionDenied { op: &'static str },
    /// It exists already (a machine of that name).
    #[error("boxd {op}: already exists")]
    AlreadyExists { op: &'static str },
    /// boxd didn't answer in time or couldn't be reached: worth another
    /// try later.
    #[error("boxd {op} could not be reached: {why}")]
    Unavailable { op: &'static str, why: String },
    /// boxd refused for another reason.
    #[error("boxd {op} failed: {why}")]
    Failed { op: &'static str, why: String },
}

impl BoxdError {
    /// Whether the call was refused as out of the key's reach: a machine
    /// private to another account, or none at all.
    #[must_use]
    pub const fn is_out_of_reach(&self) -> bool {
        matches!(self, Self::NotFound { .. } | Self::PermissionDenied { .. })
    }

    /// Whether another try later may succeed.
    #[must_use]
    pub const fn is_transient(&self) -> bool {
        matches!(self, Self::Unavailable { .. })
    }

    /// Keep the error category, never a provider message or endpoint.
    pub(super) fn redact_secret(mut self) -> Self {
        if let Self::Failed { why, .. } | Self::Unavailable { why, .. } = &mut self {
            *why = "secret operation failed".into();
        }
        self
    }
}

pub(super) fn validate_plan_switch(
    id: &str,
    expected: &BTreeMap<String, String>,
    labels: &BTreeMap<String, String>,
    old: Option<&str>,
    new: Option<&str>,
) -> Result<(), BoxdError> {
    const OP: &str = "UpdateMachineSpec";
    validate_plan_field(OP, id)?;
    for name in old.into_iter().chain(new) {
        validate_plan_field(OP, name)?;
    }
    for key in expected.keys().chain(labels.keys()) {
        if expected.get(key) != labels.get(key)
            && !matches!(
                key.as_str(),
                "aura.plan" | "aura.plan_binding" | "aura.model_revision" | "aura.model_nonce"
            )
        {
            return Err(BoxdError::PermissionDenied { op: OP });
        }
    }
    Ok(())
}

pub(super) fn validate_plan_field(op: &'static str, field: &str) -> Result<(), BoxdError> {
    if field.is_empty() || field.trim() != field {
        return Err(BoxdError::Failed {
            op,
            why: "invalid plan secret parameter".into(),
        });
    }
    Ok(())
}

pub(super) fn validate_runner(
    vm: &NewHubVm,
    secret: &str,
    snapshot: &str,
) -> Result<(), BoxdError> {
    if [vm.name.as_str(), secret, snapshot]
        .iter()
        .any(|s| s.trim().is_empty())
    {
        return Err(BoxdError::Failed {
            op: "CreateVm",
            why: "a runner requires a name, a named secret and a clean snapshot".into(),
        });
    }
    Ok(())
}

pub(super) fn validate_runner_secret(secret: &str, value: &str) -> Result<(), BoxdError> {
    if secret.trim().is_empty() || value.trim().is_empty() {
        return Err(BoxdError::Failed {
            op: "SetVar",
            why: "a runner secret requires a name and value".into(),
        });
    }
    Ok(())
}

/// Immutable first capture. Boxd resolves an ID to its latest version,
/// so check the version both before and after restoration.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
pub struct Capture {
    pub id: String,
    pub name: String,
    pub version: u64,
}

/// Private, capability-free association stored by the trusted publisher.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct BuildSnapshot {
    pub build: String,
    pub commit: String,
    pub sha256: String,
    pub snapshot: Capture,
}

/// boxd as making a hub uses it, with one key, in one org.
#[async_trait]
pub trait Boxd: Send + Sync {
    /// The machine called `name`, if this key sees one.
    async fn get(&self, name: &str) -> Result<Option<Vm>, BoxdError>;

    /// The machines this key sees that carry every label in `labels`
    /// (all of them when `labels` is empty).
    async fn list(&self, labels: &[(&str, &str)]) -> Result<Vec<Vm>, BoxdError>;

    /// Create `vm`, isolated and private, and say what boxd made.
    async fn create(&self, vm: &NewHubVm) -> Result<Vm, BoxdError>;

    /// Is the configured organization's machine limit reached at the
    /// create endpoint? Absence is unknown, never permission to allocate.
    async fn machine_limit_reached(&self) -> Option<bool> {
        None
    }

    /// Read-only diagnostic for refused image builds. No balances or
    /// account details leave the adapter. Unknown is not zero.
    async fn credits_depleted(&self) -> Option<bool> {
        None
    }

    /// Allocate a clean, timed publisher scratch machine or restore a build.
    async fn build_machine(
        &self,
        _vm: &NewHubVm,
        _snapshot: Option<&Capture>,
    ) -> Result<(Vm, String), BoxdError> {
        Err(BoxdError::PermissionDenied { op: "CreateVm" })
    }

    /// Pin the fresh instance's default HTTPS proxy to its claimed node.
    async fn pin_node_port(&self, id: &str) -> Result<(), BoxdError>;

    /// Allow non-browser API requests to the authenticated node on this instance.
    async fn disable_node_challenge(&self, id: &str) -> Result<(), BoxdError>;

    /// Disarm the cancellation timer only after a verified claim.
    async fn retain_claimed(&self, _id: &str) -> Result<(), BoxdError> {
        Err(BoxdError::PermissionDenied {
            op: "SetDeleteAfter",
        })
    }

    /// Capture only an unclaimed publisher scratch instance by ID.
    async fn capture(&self, _id: &str, _name: &str) -> Result<Capture, BoxdError> {
        Err(BoxdError::PermissionDenied {
            op: "CreateSnapshot",
        })
    }

    /// False only while this exact first version is pending.
    async fn ready(&self, _capture: &Capture) -> Result<bool, BoxdError> {
        Err(BoxdError::PermissionDenied { op: "GetSnapshot" })
    }

    /// Allocate a private, isolated runner with one named host-bound secret.
    /// `snapshot` must be a server-reviewed, clean toolchain snapshot: boxd
    /// merges the snapshot's spec and restores its disk and memory. Only the
    /// create reply can establish the new instance's immutable identity.
    async fn create_runner(
        &self,
        _vm: &NewHubVm,
        _secret: &str,
        _snapshot: &str,
    ) -> Result<(Vm, String), BoxdError> {
        Err(BoxdError::PermissionDenied { op: "CreateVm" })
    }

    /// Read the current machine and its immutable provider ID together.
    /// Compare that ID with the allocation before using it for [`Self::exec`].
    async fn runner_instance(&self, _name: &str) -> Result<(Vm, String), BoxdError> {
        Err(BoxdError::PermissionDenied { op: "GetVm" })
    }

    /// Set a private, unattached secret for GitHub request headers only.
    async fn set_runner_secret(&self, _secret: &str, _value: &str) -> Result<(), BoxdError> {
        Err(BoxdError::PermissionDenied { op: "SetVar" })
    }

    /// Write short-lived owner access, never refresh credentials. The API
    /// supplies the private name; the plan fixes the sole allowed host.
    async fn set_plan_secret(
        &self,
        plan: ManagedPlan,
        name: &str,
        value: &str,
    ) -> Result<(), BoxdError>;

    /// After verifying the digest, attach to the fresh allocation's ID only.
    async fn attach_plan_secret(&self, id: &str, name: &str) -> Result<(), BoxdError>;

    /// Conditionally replace only the managed plan attachment and model labels.
    /// Reject changes to instance, expected labels or private access, and never reboot.
    async fn switch_plan(
        &self,
        id: &str,
        expected: &BTreeMap<String, String>,
        labels: &BTreeMap<String, String>,
        old: Option<&str>,
        new: Option<&str>,
    ) -> Result<(), BoxdError>;

    /// Revoke the private secret. Already absent is success.
    async fn remove_plan_secret(&self, name: &str) -> Result<(), BoxdError>;

    /// Start (wake) the machine called `name`.
    async fn start(&self, name: &str) -> Result<(), BoxdError>;

    /// Hibernate (put to sleep) the machine called `name`; [`Self::start`]
    /// wakes it.
    async fn hibernate(&self, name: &str) -> Result<(), BoxdError>;

    /// Destroy the machine called `name`; one already gone is fine.
    async fn destroy(&self, name: &str) -> Result<(), BoxdError>;

    /// Run `command` (`sh -c`) on `name` (or immutable provider ID) as
    /// its login user, with `stdin` and at most `timeout`.
    async fn exec(
        &self,
        name: &str,
        command: &str,
        stdin: Option<Vec<u8>>,
        timeout: Duration,
    ) -> Result<ExecOut, BoxdError>;
}
