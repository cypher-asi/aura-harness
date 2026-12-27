//! `aura cloud` and the hidden `aura node` subcommands.

use clap::{Args, Subcommand};

/// `aura cloud` parent command.
#[derive(Args, Debug)]
pub struct CloudCommand {
    /// Cloud subcommand to run.
    #[command(subcommand)]
    pub action: CloudSubcommand,
}

/// Subcommands under `aura cloud`.
#[derive(Subcommand, Debug)]
pub enum CloudSubcommand {
    /// Sign in to boxd and store an API key in `AURA_HOME/.env`.
    Setup,
    /// Show the cloud settings, where the key came from and the placed agents.
    Status,
    /// Time the merge queue's check on a fresh machine of each size boxd
    /// allows (cold, then warm), destroy each, and write the timings and
    /// costs to `AURA_HOME/queue-bench.md`. Billed by boxd.
    QueueBench {
        /// Sizes to try (`8x32,16x64`); default every size the org may use.
        #[arg(long, value_delimiter = ',')]
        sizes: Vec<aura_config::MachineSize>,
        /// The repository (`owner/name` or URL); default `origin` here.
        #[arg(long)]
        repo: Option<String>,
    },
    /// Start or refresh your cloud hub and enable agent launches and
    /// access to existing merge runners. Uses your Aura sign-in and
    /// Aura's boxd account. Safe to run again.
    Activate {
        /// Accepted for scripts; nothing is asked any more.
        #[arg(long)]
        yes: bool,
    },
    /// Grant your cloud hub's key, so it calls aura-api as itself with no
    /// ZID session (`docs/cloud-isolation.md` I3). Prints the grant.
    GrantHub {
        /// The hub's public key, as `aura hub key` prints it (the whole
        /// JSON, or just its `jwk`). With --orchestrate, defaults to the current grant.
        #[arg(long, required_unless_present = "orchestrate")]
        key: Option<String>,
        /// Delegate agent launches and existing runner access to this live cloud key.
        #[arg(long)]
        orchestrate: bool,
    },
    /// Revoke your cloud hub's access to aura-api, stop its machine, and
    /// list what to rotate by hand (`docs/cloud-isolation.md` I9).
    RevokeHub {
        /// Do it; without this, only say what it does.
        #[arg(long)]
        yes: bool,
    },
}

/// `aura node` parent command.
#[derive(Args, Debug)]
pub struct NodeCommand {
    /// Node subcommand to run.
    #[command(subcommand)]
    pub action: NodeSubcommand,
}

/// Subcommands under `aura node`.
#[derive(Subcommand, Debug)]
pub enum NodeSubcommand {
    /// Hand this machine's node its hub's tokens (a `NodeClaim` on stdin).
    Claim {
        /// Read the claim from stdin (the only way it is accepted).
        #[arg(long)]
        stdin: bool,
        /// Replace only the current claim's model plans, at a newer revision.
        #[arg(long, requires = "stdin")]
        model_only: bool,
    },
    /// Print the node protocol this build speaks; the hub refuses to put
    /// a build older than itself on its machines.
    Protocol,
    /// Save the work in this folder (the machine's workspace) as a
    /// checkpoint on `origin` under `refs/aura/wip/<member>/<branch>`, and
    /// print one `aura-checkpoint:` line saying how it went.
    Checkpoint {
        /// The member's agent id, hex.
        #[arg(long)]
        member: String,
        /// Size limit of the uncommitted files it carries, in MB.
        #[arg(long, default_value_t = 100)]
        max_mb: u64,
    },
    /// Restore the member's newest checkpoint from `origin` into this
    /// folder, and print one `aura-checkpoint:` line saying how it went.
    Restore {
        /// The member's agent id, hex.
        #[arg(long)]
        member: String,
    },
}

/// `aura hub` parent command.
#[derive(Args, Debug)]
pub struct HubCommand {
    /// Hub subcommand to run.
    #[command(subcommand)]
    pub action: HubSubcommand,
}

/// Subcommands under `aura hub`.
#[derive(Subcommand, Debug)]
pub enum HubSubcommand {
    /// Run the hub with no UI until stopped (`SIGTERM`): the cloud hub's
    /// service (`docs/aura-in-the-cloud.md` P4).
    Serve {
        /// Data directory (default: `AURA_DATA_DIR` or `./aura_data`).
        #[arg(long)]
        dir: Option<std::path::PathBuf>,
        /// Model provider: `anthropic` (default) or `mock`.
        #[arg(long, default_value = "anthropic")]
        provider: String,
        /// Open the door clients attach to (`aura desktop --hub`) on this
        /// address, such as `127.0.0.1:8740`; only the ZID account this
        /// hub is signed in with gets in.
        #[arg(long)]
        listen: Option<std::net::SocketAddr>,
        /// Run as a cloud hub (`docs/aura-in-the-cloud.md` P6a): run no
        /// agent here and place every one on a machine of its own.
        /// Refused by a build with `local-shell`.
        #[arg(long)]
        cloud: bool,
    },
    /// Print this build's cargo features, one per line (`none` when it
    /// has none): what a desktop checks before trusting a cloud hub.
    BuildFeatures,
    /// Make the hub's own Ed25519 key (`AURA_HOME/hub/hub.key`, `0600`)
    /// if it has none, and print its public half as JSON for the device
    /// that grants it (`docs/cloud-isolation.md` I3).
    Key,
    /// Keep what the hub calls aura-api as, once a device granted its
    /// key: its id, its user and aura-api's origin.
    Granted {
        /// The hub's id (the `hubs` row's `hub_id`).
        #[arg(long)]
        hub_id: String,
        /// Its user, a ZID identity id: the only account its door lets in.
        #[arg(long)]
        user: String,
        /// aura-api's origin (default `AURA_API_URL`, else
        /// `https://api.aura.ai`).
        #[arg(long)]
        api: Option<String>,
    },
    /// What aura-api runs on a new cloud hub's machine, as its login user:
    /// install the hub's unit, check it, or write its key or its
    /// machine's name from stdin.
    #[command(hide = true)]
    CloudSetup {
        /// The step.
        #[arg(value_enum)]
        step: CloudSetupStep,
    },
}

/// A step of `aura hub cloud-setup`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum CloudSetupStep {
    /// Install the hub's unit. Start it only after granting its key.
    Unit,
    /// Check the hub runs `--cloud` as `aura-hub`, without sudo or
    /// `local-shell`: prints `ok` or why not.
    Check,
    /// Write the hub's boxd key, read from stdin.
    KeyFile,
    /// Write the hub's machine name, read from stdin.
    MachineFile,
}
