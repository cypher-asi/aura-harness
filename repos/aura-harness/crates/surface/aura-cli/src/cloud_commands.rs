//! `aura cloud setup|status|queue-bench|activate|grant-hub|revoke-hub` and the hidden `aura node claim --stdin|protocol`.

use std::io::Read;

use crate::cli::{CloudCommand, CloudSubcommand, NodeCommand, NodeSubcommand};
use anyhow::Context;

mod activate;
mod hub_grant;
mod queue_bench;

fn aura_home() -> anyhow::Result<std::path::PathBuf> {
    Ok(aura_config::AuraHome::resolve()
        .context("resolving AURA_HOME")?
        .path)
}

/// `aura cloud ...`.
///
/// # Errors
///
/// When setup fails or the settings can't be read.
pub(crate) async fn cmd_cloud(args: CloudCommand) -> anyhow::Result<()> {
    match args.action {
        CloudSubcommand::Setup => cloud_setup().await,
        CloudSubcommand::Status => cloud_status().await,
        CloudSubcommand::QueueBench { sizes, repo } => queue_bench::queue_bench(sizes, repo).await,
        CloudSubcommand::Activate { yes: _ } => activate::activate().await,
        CloudSubcommand::GrantHub { key, orchestrate } => {
            hub_grant::grant_hub(key.as_deref(), orchestrate).await
        }
        CloudSubcommand::RevokeHub { yes } => revoke_hub(yes).await,
    }
}

/// `aura cloud revoke-hub`: with `yes`, revoke the user's cloud hub and
/// stop its machine; else say what that does.
async fn revoke_hub(yes: bool) -> anyhow::Result<()> {
    if !yes {
        println!(
            "{}",
            aura_app::hub_revoke::warning("aura cloud revoke-hub --yes")
        );
        return Ok(());
    }
    let auth = aura_auth::AuthManager::new().context("loading sign-in state")?;
    let zid = auth
        .zid_access_token(60)
        .await
        .context("renewing the ZID sign-in")?
        .context("sign in with ZID first (aura login)")?;
    let (config, _) = resolved_config().await?;
    let revoked = aura_app::hub_revoke::revoke_with(&config, &zid).await?;
    println!("{}", aura_app::hub_revoke::describe(&revoked));
    Ok(())
}

/// The data directory a session here would use, whose Integrations
/// panel may hold boxd's key: `AURA_DATA_DIR`, else `./aura_data`.
fn data_dir() -> std::path::PathBuf {
    std::env::var_os("AURA_DATA_DIR").map_or_else(
        || std::path::PathBuf::from("./aura_data"),
        std::path::PathBuf::from,
    )
}

/// The cloud settings with the Integrations panel's stored boxd key over
/// the environment's, and where the key came from.
async fn resolved_config() -> anyhow::Result<(
    aura_config::CloudConfig,
    aura_app::integrations::cloud::BoxdKeySource,
)> {
    tokio::task::spawn_blocking(|| {
        let config = aura_config::CloudConfig::reload().context("reading the cloud settings")?;
        Ok(aura_app::integrations::cloud::cloud_config_in(
            &data_dir(),
            config,
        ))
    })
    .await
    .context("reading the cloud settings")?
}

/// `aura cloud setup`: sign in to boxd and save the key, unless the
/// Integrations panel already stored one (it wins over `.env`).
async fn cloud_setup() -> anyhow::Result<()> {
    let (_, source) = resolved_config().await?;
    if source == aura_app::integrations::cloud::BoxdKeySource::Integrations {
        println!(
            "boxd's key is stored in the Integrations panel and cloud mode uses it; \
             nothing to set up. Disconnect boxd there to set up a new one."
        );
        return Ok(());
    }
    let env_file = aura_home()?.join(".env");
    println!(
        "Signing in to boxd; the API key goes to {} (mode 600).",
        env_file.display()
    );
    let key = aura_app::cloud::setup::run(dirs::home_dir().as_deref(), &env_file)
        .await
        .context("cloud setup")?;
    println!("Saved boxd key {key}. Use /cloud in the app to move an agent to its own machine.");
    Ok(())
}

/// `aura cloud status`: the settings, where the key came from and the
/// placed agents.
async fn cloud_status() -> anyhow::Result<()> {
    let (config, source) = resolved_config().await?;
    print_credential(&config);
    println!("boxd key from: {source}");
    print_env_report();
    print_settings(&config);
    print_identity(&config);
    let placements = aura_home()?.join("cloud").join("placements.json");
    match std::fs::read_to_string(&placements) {
        Ok(text) => print_owners(&text),
        Err(_) => println!("no agents placed yet"),
    }
    Ok(())
}

/// Who new cloud work runs as: the ZID sign-in it needs, and the hub.
fn print_identity(config: &aura_config::CloudConfig) {
    let session = aura_auth::AuthManager::new()
        .ok()
        .and_then(|auth| auth.vault().zid_session());
    match (session, config.require_zid) {
        (Some(session), _) => println!("ZID: {} ({})", session.email, session.identity_id),
        (None, true) => println!("ZID: not signed in ({})", aura_config::ZID_REQUIRED_NOTICE),
        (None, false) => println!("ZID: not signed in (AURA_CLOUD_REQUIRE_ZID=0: not required)"),
    }
    println!("hub: this computer (a cloud hub comes with docs/aura-in-the-cloud.md P6a)");
}

fn print_credential(config: &aura_config::CloudConfig) {
    match &config.credential {
        Some(credential) => println!("boxd credential: {credential}"),
        None => println!(
            "boxd credential: none ({})",
            aura_config::MISSING_CREDENTIAL_NOTICE
        ),
    }
}

/// The `.env` files loaded at startup and any warnings about them.
fn print_env_report() {
    if let Some(report) = aura_config::env_file::report() {
        for file in report.loaded_files() {
            println!("loaded: {}", file.display());
        }
        for warning in report.warnings() {
            println!("warning: {warning}");
        }
    }
}

fn print_settings(config: &aura_config::CloudConfig) {
    println!("endpoint: {}", config.base_url());
    println!(
        "region: {}",
        config.region.as_deref().unwrap_or("fra (default)")
    );
    println!("machine size: {}", config.size);
    println!(
        "sleep: hibernate after {}s idle; isolated: {}; fork on spawn: {}",
        config.idle_hibernate_secs, config.isolated, config.fork_on_spawn
    );
    println!("builds: from the cloud (build provider or runner cache), upload as fallback");
}

/// `aura node claim --stdin` and `aura node protocol`: run inside a cloud
/// machine by the hub.
///
/// # Errors
///
/// When the claim can't be read or the node refuses it.
pub(crate) async fn cmd_node(args: NodeCommand) -> anyhow::Result<()> {
    match args.action {
        NodeSubcommand::Protocol => {
            println!("{}", aura_core_protocol::cloud::NODE_PROTOCOL);
            Ok(())
        }
        NodeSubcommand::Checkpoint { member, max_mb } => node_checkpoint(member, max_mb).await,
        NodeSubcommand::Restore { member } => node_restore(&member).await,
        NodeSubcommand::Claim { stdin, model_only } => {
            if !stdin {
                anyhow::bail!("the claim is only read from stdin: aura node claim --stdin");
            }
            let claim = read_claim()?;
            let data_dir = aura_node::NodeConfig::from_env().data_dir;
            let socket = aura_node::cloud_node::claim_socket_path(&data_dir);
            if model_only {
                let revision =
                    aura_node::cloud_node::send_model_claim(&socket, &claim, placeholder).await?;
                println!("{}", serde_json::json!({"revision": revision}));
                return Ok(());
            }
            let mut parsed: aura_core_protocol::cloud::NodeClaim =
                serde_json::from_slice(&claim).context("parsing the claim")?;
            let filled = aura_node::cloud_node::fill_placeholders(&mut parsed, placeholder)
                .map_err(anyhow::Error::msg)?;
            eprintln!(
                "plans with a placeholder: {filled} of {}",
                parsed.plans.len()
            );
            if let Some(git) = &parsed.git {
                eprintln!(
                    "git: branch {}, GitHub token {}",
                    git.branch,
                    if git.placeholder.is_some() {
                        "placeholder set"
                    } else {
                        "none"
                    }
                );
            }
            let claim = serde_json::to_vec(&parsed).context("encoding the claim")?;
            let answer = aura_node::cloud_node::send_claim(&socket, &claim).await?;
            println!("{}", String::from_utf8_lossy(&answer));
            Ok(())
        }
    }
}

/// `aura node checkpoint`: save this folder's work for `member` and
/// print how it went, one line the hub reads.
async fn node_checkpoint(member: String, max_mb: u64) -> anyhow::Result<()> {
    use aura_exec_tools::git_tool::checkpoint::{checkpoint, CheckpointRequest, Report};
    let root = std::env::current_dir().context("reading the current folder")?;
    let request = CheckpointRequest {
        max_bytes: max_mb.saturating_mul(1024 * 1024),
        ..CheckpointRequest::new(member)
    };
    let report = match checkpoint(&root, &request).await {
        Ok(saved) => Report::Saved(saved),
        Err(failed) => Report::Failed(failed),
    };
    println!("{}", report.line());
    Ok(())
}

/// `aura node restore`: bring `member`'s newest checkpoint into this
/// folder and print how it went, one line the hub reads.
async fn node_restore(member: &str) -> anyhow::Result<()> {
    use aura_exec_tools::git_tool::checkpoint::{restore, Report};
    let root = std::env::current_dir().context("reading the current folder")?;
    println!("{}", Report::Restore(restore(&root, member).await).line());
    Ok(())
}

/// A boxd secret's placeholder: from this process's environment, or a
/// login shell's (boxd exports secrets in login shells; a value added
/// after boot shows up there first).
fn placeholder(name: &str) -> Option<String> {
    if let Ok(value) = std::env::var(name) {
        return Some(value);
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let output = std::process::Command::new("bash")
        .args(["-lc", &format!("printf %s \"${{{name}:-}}\"")])
        .output()
        .ok()?;
    let value = String::from_utf8(output.stdout).ok()?;
    (!value.is_empty()).then_some(value)
}

/// Each user with placed agents, by display name, and their machines.
fn print_owners(placements: &str) {
    let Ok(file) = serde_json::from_str::<serde_json::Value>(placements) else {
        println!("placements file is unreadable");
        return;
    };
    let mut owners: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    if let Some(agents) = file.get("agents").and_then(|a| a.as_object()) {
        for placed in agents.values() {
            let name = placed
                .get("owner_name")
                .and_then(|n| n.as_str())
                .map_or_else(
                    || match placed
                        .get("owner")
                        .and_then(|o| o.get("kind"))
                        .and_then(|k| k.as_str())
                    {
                        Some("zid") => "a ZID user".to_string(),
                        _ => "local profile".to_string(),
                    },
                    str::to_string,
                );
            let machine = placed
                .get("machine")
                .and_then(|m| m.as_str())
                .unwrap_or("?")
                .to_string();
            owners.entry(name).or_default().push(machine);
        }
    }
    if owners.is_empty() {
        println!("no agents placed yet");
    }
    for (owner, machines) in owners {
        println!(
            "{owner}: {} machine{} ({})",
            machines.len(),
            if machines.len() == 1 { "" } else { "s" },
            machines.join(", ")
        );
    }
}

fn read_claim() -> anyhow::Result<Vec<u8>> {
    let mut claim = Vec::new();
    std::io::stdin()
        .take(64 * 1024 + 1)
        .read_to_end(&mut claim)
        .context("reading the claim")?;
    anyhow::ensure!(claim.len() <= 64 * 1024, "claim too large");
    Ok(claim)
}
