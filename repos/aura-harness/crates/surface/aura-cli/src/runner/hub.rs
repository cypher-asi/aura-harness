//! `aura hub serve`: the hub with no UI, as a service
//! (`docs/aura-in-the-cloud.md` P4, P5 and P6a).

use anyhow::Context;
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
    let listen = match listen {
        Some(addr) => Some(hub_door(addr)?),
        None => None,
    };
    aura_app::hub_serve::serve(&options, listen).await
}

/// The door at `addr`, letting in the zID account this hub is signed in
/// with.
fn hub_door(addr: std::net::SocketAddr) -> anyhow::Result<aura_app::hub_serve::Listen> {
    let auth = aura_auth::AuthManager::new().context("loading sign-in state")?;
    let session = auth.vault().zid_session().context(
        "the hub's door lets in only its owner: sign in with zID on the hub first (aura login)",
    )?;
    let doorman = aura_app::hub_serve::ZidDoorman::new(
        &aura_zauth::ZauthConfig::default(),
        session.identity_id.clone(),
    )?;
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
