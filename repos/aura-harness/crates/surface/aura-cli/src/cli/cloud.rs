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
    /// Make your cloud hub on boxd, or finish or refresh it
    /// (`docs/aura-in-the-cloud.md` P6a): its private, isolated machine,
    /// the cloud build, its service and checks, its own `org`-kind boxd
    /// key and its aura-api grant. Safe to run again; each run gives the
    /// hub a new key and deletes the one before.
    Activate {
        /// Mint the hub's key with an org admin's boxd key read from stdin
        /// (default: this computer's own key). It is used on this computer
        /// only: never sent to the hub, stored or logged.
        #[arg(long, conflicts_with = "hub_key_stdin")]
        admin_key_stdin: bool,
        /// Give the hub an `org`-kind boxd key you minted by hand, read
        /// from stdin, when boxd won't let an API key mint one.
        #[arg(long)]
        hub_key_stdin: bool,
        /// Confirm without a prompt, for scripts: before anything is made,
        /// the run lists the org's other members and your machines that
        /// aren't isolated, and asks.
        #[arg(long)]
        yes: bool,
    },
    /// Grant your cloud hub's key, so it calls aura-api as itself with no
    /// zID session (`docs/cloud-isolation.md` I3). Prints the grant.
    GrantHub {
        /// The hub's public key, as `aura hub key` prints it (the whole
        /// JSON, or just its `jwk`).
        #[arg(long)]
        key: String,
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
        /// address, such as `127.0.0.1:8740`; only the zID account this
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
        /// Its user, a zID identity id: the only account its door lets in.
        #[arg(long)]
        user: String,
        /// aura-api's origin (default `AURA_API_URL`, else
        /// `https://api.aura.ai`).
        #[arg(long)]
        api: Option<String>,
    },
}
