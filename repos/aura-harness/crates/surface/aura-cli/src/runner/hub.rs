//! `aura hub serve`: the hub with no UI, as a service
//! (`docs/aura-in-the-cloud.md` P4, P5 and P6a).

use anyhow::Context;
use aura_app::hub_access;
use aura_app::hub_mode::HubMode;
use aura_app::session;

/// Whether this build has the `local-shell` feature (the `/ws/terminal`
/// PTY and the preview tunnel), which a cloud hub must not have.
const LOCAL_SHELL: bool = cfg!(feature = "local-shell");

/// `aura hub`: serve the hub, or report this build's features.
pub(super) async fn cmd_hub(args: crate::cli::HubCommand) -> anyhow::Result<()> {
    match args.action {
        crate::cli::HubSubcommand::Serve {
            dir,
            provider,
            listen,
            cloud,
        } => serve(dir, provider, listen, cloud).await,
        crate::cli::HubSubcommand::BuildFeatures => {
            println!("{}", build_features().join("\n"));
            Ok(())
        }
        crate::cli::HubSubcommand::Key => {
            let key = hub_access::ensure_key(&hub_access::folder()?)?;
            println!("{}", hub_access::public_key(&key));
            Ok(())
        }
        crate::cli::HubSubcommand::Granted { hub_id, user, api } => {
            let grant = hub_access::GrantFile {
                api: api.unwrap_or_else(aura_config::aura_api_env::aura_api_origin),
                hub_id,
                user,
            };
            hub_access::write_grant(&hub_access::folder()?, &grant)
        }
    }
}

/// The cargo features this build has, or `["none"]`.
fn build_features() -> Vec<&'static str> {
    let features: Vec<&'static str> = [("local-shell", LOCAL_SHELL)]
        .into_iter()
        .filter_map(|(name, on)| on.then_some(name))
        .collect();
    if features.is_empty() {
        vec!["none"]
    } else {
        features
    }
}

/// `aura hub serve`: the hub with no UI, as a service.
async fn serve(
    dir: Option<std::path::PathBuf>,
    provider: String,
    listen: Option<std::net::SocketAddr>,
    cloud: bool,
) -> anyhow::Result<()> {
    aura_app::app_log::start();
    let mode = if cloud {
        HubMode::Cloud
    } else {
        HubMode::Local
    };
    if let Some(refusal) = mode.refusal(LOCAL_SHELL) {
        tracing::error!(refusal, "The hub won't start");
        anyhow::bail!(refusal);
    }
    let options = session::SessionOptions {
        dir,
        provider,
        mode,
        ..session::SessionOptions::default()
    };
    let auth = aura_auth::AuthManager::new().context("loading sign-in state")?;
    let owner = if mode.is_cloud() {
        let owner = cloud_access(&auth)?;
        Some(owner)
    } else {
        None
    };
    let listen = match listen {
        Some(addr) => Some(hub_door(addr, &auth, owner)?),
        None => None,
    };
    aura_app::hub_serve::serve(&options, listen).await
}

/// A cloud hub's access to aura-api: refused with a zID session on disk,
/// else its grant loaded and its heartbeat started; the grant's user,
/// who alone gets in at its door.
fn cloud_access(auth: &aura_auth::AuthManager) -> anyhow::Result<String> {
    let database_url = aura_config::env_file::var("DATABASE_URL").is_some()
        || aura_config::env_file::var("DATABASE_URL_UNPOOLED").is_some();
    let refusal = hub_access::refusal(auth.vault().zid_session().is_some())
        .or_else(|| hub_access::database_url_refusal(database_url));
    if let Some(refusal) = refusal {
        tracing::error!(refusal, "The hub won't start");
        anyhow::bail!(refusal);
    }
    let (grant, api) = hub_access::load(&hub_access::folder()?)?;
    hub_access::install(std::sync::Arc::clone(&api));
    hub_access::spawn_heartbeat(api);
    Ok(grant.user)
}

/// The door at `addr`, letting in only the hub's owner: `owner` (a cloud
/// hub's grant's user) or else the zID account this hub is signed in with.
fn hub_door(
    addr: std::net::SocketAddr,
    auth: &aura_auth::AuthManager,
    owner: Option<String>,
) -> anyhow::Result<aura_app::hub_serve::Listen> {
    let owner = match owner {
        Some(owner) => owner,
        None => auth.vault().zid_session().map(|s| s.identity_id).context(
            "the hub's door lets in only its owner: sign in with zID on the hub first (aura login)",
        )?,
    };
    let doorman = aura_app::hub_serve::ZidDoorman::new(&aura_zauth::ZauthConfig::default(), owner)?;
    Ok(aura_app::hub_serve::Listen {
        addr,
        doorman: std::sync::Arc::new(doorman),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_reports_local_shell_exactly_when_it_has_it() {
        let features = build_features();
        assert_eq!(features.contains(&"local-shell"), LOCAL_SHELL);
        assert_eq!(features == ["none"], !LOCAL_SHELL);
    }

    #[test]
    fn a_cloud_hub_from_this_build_is_refused_only_with_local_shell() {
        assert_eq!(HubMode::Cloud.refusal(LOCAL_SHELL).is_some(), LOCAL_SHELL);
    }
}
