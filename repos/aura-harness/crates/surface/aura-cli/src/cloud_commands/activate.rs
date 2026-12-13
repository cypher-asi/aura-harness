//! `aura cloud activate`: make, or finish making, the user's cloud hub.
//! aura-api makes it in Aura's boxd account (`POST /v1/hub/cloud`,
//! `docs/aura-in-the-cloud.md` section 4, "Activation"), the same call the
//! coordinator's switch makes; this prints each step. With a hub that
//! runs, it refreshes it when its key or build is due.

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
    // Asked even when the hub runs: aura-api then rotates its key or
    // installs a newer build when one is due, and otherwise changes
    // nothing.
    let switch = HubSwitch::for_user(auth);
    println!("Making or refreshing your cloud hub in Aura's boxd account; a new one takes a few minutes.");
    let on_line = |line: String| println!("- {line}");
    let made = switch.make(&on_line).await.map_err(|why| {
        anyhow::anyhow!("your cloud hub wasn't made: {why}. Run this again to retry")
    })?;
    println!("{}", made.describe());
    Ok(())
}
