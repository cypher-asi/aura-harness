//! `aura cloud activate`: make, or finish making, the user's cloud hub.
//! aura-api makes it in Aura's boxd account (`POST /v1/hub/cloud`,
//! `docs/aura-in-the-cloud.md` section 4, "Activation"), the same call the
//! coordinator's switch makes; this prints each step.

use std::sync::Arc;

use anyhow::Context;
use aura_app::hub_switch::HubSwitch;

/// Make the hub through aura-api, a line per step.
///
/// # Errors
/// Without a zID sign-in, or why aura-api didn't make it.
pub(super) async fn activate() -> anyhow::Result<()> {
    let auth = Arc::new(aura_auth::AuthManager::new().context("loading sign-in state")?);
    auth.zid_access_token(super::hub_grant::FRESH_MARGIN_SECS)
        .await
        .context("renewing the zID sign-in")?
        .context("sign in with zID first (aura login)")?;
    let switch = HubSwitch::for_user(auth);
    if let Some(row) = switch.running().await.map_err(anyhow::Error::msg)? {
        let machine = row.machine.as_deref().unwrap_or("its machine");
        println!("Your cloud hub already runs on {machine}.");
        return Ok(());
    }
    println!("Making your cloud hub in Aura's boxd account. This takes a few minutes.");
    let on_line = |line: String| println!("- {line}");
    let made = switch.make(&on_line).await.map_err(|why| {
        anyhow::anyhow!("your cloud hub wasn't made: {why}. Run this again to retry")
    })?;
    println!("{}", made.describe());
    Ok(())
}
