//! Errors from the cloud layer. Every variant names the operation and,
//! where there is one, the machine or snapshot it was about.

use std::borrow::Cow;
use std::path::PathBuf;
use std::time::Duration;

use thiserror::Error;

use crate::glibc::GlibcVersion;

/// Result alias for this crate.
pub type CloudResult<T> = Result<T, CloudError>;

/// Local route checks never include labels, credentials or remote response text.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum ModelRouteError {
    #[error("The agent's VM binding is missing or invalid. Refresh VM status before retrying.")]
    Binding,
    #[error("VM ownership could not be verified. Check your ZID account before retrying.")]
    Ownership,
    #[error(
        "The VM allocation changed. Refresh VM status and verify the assigned VM before retrying."
    )]
    Allocation,
    #[error("The model revision changed or is invalid. Refresh VM status and retry.")]
    Revision,
    #[error("The VM is not awake. Check VM status and retry when it is running.")]
    NotAwake,
    #[error("The VM wake or claim failed. Check VM status before retrying.")]
    Wake,
    #[error("Model selection could not be confirmed. Refresh VM status and retry or choose another model with /model.")]
    Selection,
}

/// What went wrong talking to boxd or a cloud node.
#[derive(Debug, Error)]
pub enum CloudError {
    /// No `BOXD_API_KEY` / `BOXD_TOKEN` is set.
    #[error("{}", aura_config::MISSING_CREDENTIAL_NOTICE)]
    NotConfigured,
    /// Exchanging the API key for a token failed.
    #[error("boxd sign-in failed: {0}")]
    Auth(String),
    /// A managed model grant could not be safely issued or used.
    #[error("Managed model access paused: {0} Keep this VM for file recovery.")]
    ModelRoute(#[from] ModelRouteError),
    /// Every plan account a managed machine could be given is out of
    /// its usage limit: nothing was asked of the fleet. The text says
    /// which plan and when it resets.
    #[error("{0}")]
    PlanLimit(String),
    /// Locally worded managed runner diagnostic and request reference.
    #[error("{0}")]
    ManagedRunner(String),
    /// Managed fleet access was refused; renewing a plan cannot grant it.
    #[error(
        "Cloud VM {0} refused (403). The service did not specify why. Check VM status before another launch."
    )]
    FleetDenied(&'static str),
    /// Why a managed VM request was refused: the API's own message when it
    /// sent one (`docs/cloud-boot/errors.md`), else a fixed one per code.
    #[error("Cloud VM {action} refused (403). {reason}")]
    VmRefused {
        action: &'static str,
        reason: Cow<'static, str>,
    },
    /// The API explicitly requested a recent interactive sign-in.
    #[error("Managed fleet {0} requires a recent ZID sign-in. Use /login for ZID, then retry within 10 minutes.")]
    FreshSignInRequired(&'static str),
    /// Occupancy is terminal. A diagnostic is not a placement receipt.
    #[error("Managed VM slot occupied. {0} Do not retry placement.")]
    SlotOccupied(Cow<'static, str>),
    /// A managed allocation may already exist. Never automatically replay it.
    #[error("Managed bootstrap {0}. Check the account's VM status before manually retrying.")]
    UnconfirmedBootstrap(String),
    /// A cloud launch failed (`docs/cloud-boot/errors.md`): the server's
    /// message, its next action and what cleanup left, shown as written.
    #[error("{0}")]
    Launch(Box<aura_launch::wire::LaunchFailure>),
    /// The managed service failed before issuing an allocation request.
    #[error("Managed select failed: {0}. Check fleet availability and connectivity.")]
    SelectionUnavailable(String),
    /// A gRPC call returned an error status.
    #[error("boxd {op} failed ({code}): {message}")]
    Rpc {
        /// The call (`CreateVm`, `Exec`, ...).
        op: &'static str,
        /// gRPC status code name.
        code: String,
        /// boxd's message.
        message: String,
    },
    /// A call did not finish in time.
    #[error("boxd {op} timed out after {after:?}")]
    Timeout {
        /// The call.
        op: &'static str,
        /// The limit it hit.
        after: Duration,
    },
    /// The connection to boxd could not be made.
    #[error("could not reach boxd at {endpoint}: {message}")]
    Transport {
        /// Endpoint URL.
        endpoint: String,
        /// Why.
        message: String,
    },
    /// boxd answered with something this build can't use.
    #[error("unexpected answer from boxd {op}: {message}")]
    InvalidResponse {
        /// The call.
        op: &'static str,
        /// What was wrong.
        message: String,
    },
    /// The org already has as many machines as it may.
    #[error("boxd machine limit reached: {count} of {max} machines in use")]
    MachineLimit {
        /// Machines in use.
        count: u32,
        /// The limit.
        max: u32,
    },
    /// A command run in a machine exited with an error.
    #[error("`{command}` on {machine} exited with {exit_code}: {stderr}")]
    ExecFailed {
        /// Machine name or id.
        machine: String,
        /// Command, without any secret input.
        command: String,
        /// Its exit code.
        exit_code: i32,
        /// The end of its stderr.
        stderr: String,
    },
    /// A machine or snapshot is not there.
    #[error("{what} not found: {name}")]
    NotFound {
        /// `machine` or `snapshot`.
        what: &'static str,
        /// Its name or id.
        name: String,
    },
    /// A machine named for `/cloud destroy-machine` that the account's
    /// session doesn't list: gone already, or left without a reservation.
    #[error(
        "{machine} isn't in your account's machine list, so it is already gone, or it still \
         exists without a reservation, which only Aura support can clear"
    )]
    NotInAccount {
        /// The machine's name.
        machine: String,
    },
    /// A recall found no way to the agent's machine, through boxd's proxy
    /// or its exec API; nothing was destroyed and the agent stays placed.
    #[error("machine {machine} can't be reached ({why}); moving the agent anyway loses {lost}")]
    Unreachable {
        /// The machine.
        machine: String,
        /// What failed.
        why: String,
        /// What a move without its copy loses.
        lost: String,
    },
    /// A call to a cloud node's own API failed.
    #[error("node {node} {op} failed: {message}")]
    Node {
        /// Node id (machine name).
        node: String,
        /// The call.
        op: &'static str,
        /// Why.
        message: String,
    },
    /// The fleet refused an operation in the machine's current state.
    #[error(
        "{agent} already has cloud machine {machine}, which this hub has no placement for; \
         not starting a second one (restarting the app removes machines no agent owns)"
    )]
    AlreadyHasMachine {
        /// The agent's name.
        agent: String,
        /// The machine boxd lists for it.
        machine: String,
    },

    #[error(
        "the snapshot build at {commit} failed before, so it isn't tried again until the \
         merge target moves or its lockfiles change: {error}"
    )]
    BuildFailedBefore {
        /// The commit it was built at.
        commit: String,
        /// How it failed.
        error: String,
    },

    #[error("machine {machine} is {state}: cannot {op}")]
    BadState {
        /// Machine name.
        machine: String,
        /// Its state.
        state: String,
        /// What was asked.
        op: &'static str,
    },
    /// The project's repository can't go to a machine as it is.
    #[error("{}: {message}", project.display())]
    Repo {
        /// The project folder.
        project: PathBuf,
        /// What is wrong and what to do.
        message: String,
    },
    /// Local file IO failed.
    #[error("{context}: {source}")]
    Io {
        /// What was being done.
        context: String,
        /// The error.
        #[source]
        source: std::io::Error,
    },
    /// The local aura binary needs a newer glibc than the machines have,
    /// so it would not start there. Found before any builder is made.
    #[error(
        "the aura binary at {} needs glibc {needs} but cloud machines have {has}; \
         build one with `scripts/build-cloud-binary.sh` (it installs to {}) \
         or set AURA_CLOUD_BINARY",
        path.display(),
        install_to.display()
    )]
    IncompatibleBinary {
        /// The binary that would have been uploaded.
        path: PathBuf,
        /// The newest glibc it references.
        needs: GlibcVersion,
        /// The machines' glibc.
        has: GlibcVersion,
        /// Where the hub looks for a cloud build of aura.
        install_to: PathBuf,
    },
    /// The uploaded aura binary failed to start on a builder machine.
    #[error(
        "uploaded aura binary does not run on the cloud image (builder {machine}, exit {exit_code}): {stderr}"
    )]
    BinaryDoesNotRun {
        /// The builder it was tried on.
        machine: String,
        /// Its exit code.
        exit_code: i32,
        /// The end of its stderr (e.g. the loader's complaint).
        stderr: String,
    },
    /// The aura binary to upload is older than this hub: it said so when
    /// run here, or on the base builder before the base snapshot is
    /// saved.
    #[error(
        "the aura binary at {} is older than this app (node protocol {has}, needs {needs}), \
         so cloud agents would lose their conversation between turns; rebuild it with \
         `scripts/build-cloud-binary.sh` (it installs to {}) or set AURA_CLOUD_BINARY",
        path.display(),
        install_to.display()
    )]
    StaleBinary {
        /// The binary that was uploaded.
        path: PathBuf,
        /// The node protocol it speaks; 0 from builds before the number.
        has: u32,
        /// This hub's node protocol.
        needs: u32,
        /// Where the hub looks for a cloud build of aura.
        install_to: PathBuf,
    },
    /// A machine's node is older than this hub: a turn there would start
    /// without the agent's conversation.
    #[error(
        "aura on {machine} is older than this app (node protocol {has}, needs {needs}), \
         so the agent would lose its conversation between turns; rebuild the cloud binary \
         with `scripts/build-cloud-binary.sh`, then place the agent again (bring it back \
         with /local first if it is on that machine)"
    )]
    OutdatedNode {
        /// The machine.
        machine: String,
        /// The node protocol its node speaks; 0 from nodes before the number.
        has: u32,
        /// This hub's node protocol.
        needs: u32,
    },
}

impl CloudError {
    /// Whether placement may be tried again by itself: a launch failure
    /// that asks for a retry and left nothing behind.
    #[must_use]
    pub fn is_retryable_launch(&self) -> bool {
        use aura_launch::wire::{CleanupState, Next};
        matches!(self, Self::Launch(failure)
            if matches!(failure.next, Next::Retry | Next::RetryAfter)
                && matches!(failure.cleanup, CleanupState::Nothing | CleanupState::Done))
    }

    /// Map a gRPC status for `op`.
    #[must_use]
    pub fn rpc(op: &'static str, status: &tonic::Status) -> Self {
        Self::Rpc {
            op,
            code: format!("{:?}", status.code()),
            message: status.message().to_string(),
        }
    }

    /// Whether this is a gRPC `NOT_FOUND`.
    #[must_use]
    pub fn is_not_found(&self) -> bool {
        matches!(self, Self::NotFound { .. })
            || matches!(self, Self::Rpc { code, .. } if code == "NotFound")
    }

    /// Whether this is a gRPC `PERMISSION_DENIED` (e.g. usage calls with
    /// a key that is not an org admin's).
    #[must_use]
    pub fn is_permission_denied(&self) -> bool {
        matches!(self, Self::Rpc { code, .. } if code == "PermissionDenied")
    }

    /// Whether boxd refused a machine size as above the org's quota.
    #[must_use]
    pub fn is_size_refused(&self) -> bool {
        match self {
            Self::Rpc { code, message, .. } if code == "InvalidArgument" => {
                let message = message.to_ascii_lowercase();
                ["quota", "size", "vcpu", "memory", "ceiling"]
                    .iter()
                    .any(|word| message.contains(word))
            }
            _ => false,
        }
    }

    /// Whether the cloud build is at fault (too new a glibc, too old a
    /// node protocol, or not starting on the cloud image): every start
    /// fails the same way until that file changes.
    #[must_use]
    pub fn is_cloud_binary(&self) -> bool {
        matches!(
            self,
            Self::IncompatibleBinary { .. }
                | Self::BinaryDoesNotRun { .. }
                | Self::StaleBinary { .. }
        )
    }

    /// A copy of a [`Self::is_cloud_binary`] error, given again to the
    /// starts after it; `None` for any other.
    pub(crate) fn cloud_binary_copy(&self) -> Option<Self> {
        match self {
            Self::IncompatibleBinary {
                path,
                needs,
                has,
                install_to,
            } => Some(Self::IncompatibleBinary {
                path: path.clone(),
                needs: *needs,
                has: *has,
                install_to: install_to.clone(),
            }),
            Self::BinaryDoesNotRun {
                machine,
                exit_code,
                stderr,
            } => Some(Self::BinaryDoesNotRun {
                machine: machine.clone(),
                exit_code: *exit_code,
                stderr: stderr.clone(),
            }),
            Self::StaleBinary {
                path,
                has,
                needs,
                install_to,
            } => Some(Self::StaleBinary {
                path: path.clone(),
                has: *has,
                needs: *needs,
                install_to: install_to.clone(),
            }),
            _ => None,
        }
    }

    /// An IO error with context.
    pub fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            context: context.into(),
            source,
        }
    }
}
