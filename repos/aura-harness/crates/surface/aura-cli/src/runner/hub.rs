//! `aura hub serve`: the hub with no UI, as a service
//! (`docs/aura-in-the-cloud.md` P4 and P5).

use anyhow::Context;
use aura_app::session;

/// `aura hub serve`: the hub with no UI, as a service.
pub(super) async fn cmd_hub(args: crate::cli::HubCommand) -> anyhow::Result<()> {
    let crate::cli::HubSubcommand::Serve {
        dir,
        provider,
        listen,
    } = args.action;
    aura_app::app_log::start();
    let options = session::SessionOptions {
        dir,
        provider,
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
