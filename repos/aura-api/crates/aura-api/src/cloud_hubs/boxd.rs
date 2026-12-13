//! [`Boxd`]: the few boxd calls making a cloud hub needs, as aura-api
//! makes them with the central account's key (`BOXD_API_KEY`), or, for
//! the fence check, with the hub's own `org`-kind key
//! ([`Boxd::as_key`]).
//!
//! The live client is [`super::grpc::GrpcBoxd`]; tests use
//! [`super::fake::FakeBoxd`].
//!
//! # Invariants
//!
//! - No key or token is ever logged, put in an error or returned except
//!   a freshly minted key's secret ([`MintedKey::secret`]), which the
//!   caller hands to the hub on `Exec` stdin and never stores.
//! - Every call has a bound: [`CALL_TIMEOUT`], [`CREATE_TIMEOUT`] or the
//!   `Exec`'s own.

use crate::config::Secret;
use async_trait::async_trait;
use std::collections::BTreeMap;
use std::sync::Arc;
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
#[derive(Debug, Clone, PartialEq, Eq)]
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

/// A key just minted: its id, and its secret for the hand-over only.
#[derive(Debug, Clone)]
pub struct MintedKey {
    pub id: String,
    pub secret: Secret,
}

/// A key boxd lists: never its secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyInfo {
    pub id: String,
    pub name: String,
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
    /// Whether the call was refused as out of the key's reach: what the
    /// fence check wants from the hub's own key.
    #[must_use]
    pub const fn is_out_of_reach(&self) -> bool {
        matches!(self, Self::NotFound { .. } | Self::PermissionDenied { .. })
    }

    /// Whether another try later may succeed.
    #[must_use]
    pub const fn is_transient(&self) -> bool {
        matches!(self, Self::Unavailable { .. })
    }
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

    /// Start (wake) the machine called `name`.
    async fn start(&self, name: &str) -> Result<(), BoxdError>;

    /// Hibernate (put to sleep) the machine called `name`; [`Self::start`]
    /// wakes it.
    async fn hibernate(&self, name: &str) -> Result<(), BoxdError>;

    /// Destroy the machine called `name`; one already gone is fine.
    async fn destroy(&self, name: &str) -> Result<(), BoxdError>;

    /// Run `command` (`sh -c`) on `name` as its login user, with `stdin`
    /// and at most `timeout`.
    async fn exec(
        &self,
        name: &str,
        command: &str,
        stdin: Option<Vec<u8>>,
        timeout: Duration,
    ) -> Result<ExecOut, BoxdError>;

    /// Mint an `org`-kind key called `name` in this org, expiring in
    /// `lifetime`.
    async fn mint_key(&self, name: &str, lifetime: Duration) -> Result<MintedKey, BoxdError>;

    /// The keys of this org called `name`.
    async fn keys_named(&self, name: &str) -> Result<Vec<KeyInfo>, BoxdError>;

    /// Delete the key `id`; one already gone is fine.
    async fn delete_key(&self, id: &str) -> Result<(), BoxdError>;

    /// The same boxd, acting as `key` instead (the fence check).
    fn as_key(&self, key: &Secret) -> Arc<dyn Boxd>;
}
