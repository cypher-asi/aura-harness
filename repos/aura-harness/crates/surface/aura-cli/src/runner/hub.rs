//! `aura hub serve`: the hub with no UI, as a service
//! (`docs/aura-in-the-cloud.md` P4, P5 and P6a).

use anyhow::Context;
use aura_app::hub_access;
use aura_app::hub_fence::OwnFence;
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
        crate::cli::HubSubcommand::CloudSetup { step } => {
            Ok(aura_app::hub_setup::run(setup_step(step))?)
        }
    }
}

/// The CLI's step as `aura_app::hub_setup` names it.
const fn setup_step(step: crate::cli::CloudSetupStep) -> aura_app::hub_setup::SetupStep {
    use crate::cli::CloudSetupStep as Cli;
    use aura_app::hub_setup::SetupStep;
    match step {
        Cli::Unit => SetupStep::Unit,
        Cli::Check => SetupStep::Check,
        Cli::KeyFile => SetupStep::KeyFile,
        Cli::MachineFile => SetupStep::MachineFile,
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
    if mode.is_cloud() {
        own_fence().await?;
    }
    let options = session::SessionOptions {
        dir,
        provider,
        mode,
        ..session::SessionOptions::default()
    };
    let auth = aura_auth::AuthManager::new().context("loading sign-in state")?;
    let grant_user = if mode.is_cloud() {
        Some(cloud_access(&auth)?)
    } else {
        None
    };
    let listen = match listen {
        Some(addr) => Some(hub_door(addr, &auth, mode, grant_user)?),
        None => None,
    };
    aura_app::hub_serve::serve(&options, listen).await
}

/// A cloud hub's check that its own boxd key can't reach its own machine
/// (`docs/aura-in-the-cloud.md` P6a): refused, with the reason in
/// `hub.log`, when it can or when boxd can't say.
async fn own_fence() -> anyhow::Result<()> {
    match aura_app::hub_fence::check_installed().await {
        Ok(OwnFence::Fenced { machine }) => {
            tracing::info!(%machine, "The hub's own boxd key can't reach its machine");
            Ok(())
        }
        Ok(OwnFence::NoKey) => {
            // aura-api makes hubs without a boxd key for now (C34).
            tracing::warn!("This cloud hub has no boxd key of its own, so it places no machines");
            Ok(())
        }
        Err(refusal) => {
            tracing::error!(refusal, "The hub won't start");
            anyhow::bail!(refusal)
        }
    }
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

/// The door at `addr`, letting in only the hub's owner (see
/// [`door_owner`]).
fn hub_door(
    addr: std::net::SocketAddr,
    auth: &aura_auth::AuthManager,
    mode: HubMode,
    grant_user: Option<String>,
) -> anyhow::Result<aura_app::hub_serve::Listen> {
    let zid_identity = auth.vault().zid_session().map(|s| s.identity_id);
    let owner = door_owner(mode, grant_user, zid_identity)?;
    let doorman = aura_app::hub_serve::ZidDoorman::new(&aura_zauth::ZauthConfig::default(), owner)?;
    Ok(aura_app::hub_serve::Listen {
        addr,
        doorman: std::sync::Arc::new(doorman),
    })
}

/// Who alone gets in at the hub's door. A cloud hub's is its grant's user
/// (`docs/cloud-isolation.md` I3), never a zID session; a desktop hub's
/// is the zID account it is signed in with.
fn door_owner(
    mode: HubMode,
    grant_user: Option<String>,
    zid_identity: Option<String>,
) -> anyhow::Result<String> {
    if mode.is_cloud() {
        grant_user.context("a cloud hub's door lets in only its grant's user, and it has no grant")
    } else {
        zid_identity.context(
            "the hub's door lets in only its owner: sign in with zID on the hub first (aura login)",
        )
    }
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

    const GRANT_USER: &str = "grant-user";
    const ZID_USER: &str = "zid-user";

    /// The door owner of a hub in `mode` with these sign-ins, if any.
    fn owner(mode: HubMode, grant: Option<&str>, zid: Option<&str>) -> Option<String> {
        door_owner(mode, grant.map(str::to_string), zid.map(str::to_string)).ok()
    }

    #[test]
    fn a_cloud_hub_lets_in_its_grants_user_not_a_zid_session() {
        let both = owner(HubMode::Cloud, Some(GRANT_USER), Some(ZID_USER));
        assert_eq!(both.as_deref(), Some(GRANT_USER));
        let grant_only = owner(HubMode::Cloud, Some(GRANT_USER), None);
        assert_eq!(grant_only.as_deref(), Some(GRANT_USER));
    }

    #[test]
    fn a_cloud_hub_without_a_grant_has_no_door_even_with_a_zid_session() {
        assert_eq!(owner(HubMode::Cloud, None, Some(ZID_USER)), None);
    }

    #[test]
    fn a_desktop_hub_lets_in_its_zid_session() {
        let zid_only = owner(HubMode::Local, None, Some(ZID_USER));
        assert_eq!(zid_only.as_deref(), Some(ZID_USER));
        let both = owner(HubMode::Local, Some(GRANT_USER), Some(ZID_USER));
        assert_eq!(both.as_deref(), Some(ZID_USER));
    }

    #[test]
    fn a_desktop_hub_without_a_zid_session_has_no_door() {
        let refused = door_owner(HubMode::Local, Some(GRANT_USER.to_string()), None);
        let message = refused.err().map(|e| e.to_string()).unwrap_or_default();
        assert!(message.contains("aura login"), "{message}");
    }
}
