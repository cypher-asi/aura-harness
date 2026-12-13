//! `aura cloud activate`: make, or finish making, the user's cloud hub.
//! aura-api makes it in Aura's boxd account (`POST /v1/hub/cloud`,
//! `docs/aura-in-the-cloud.md` section 4, "Activation"), the same call the
//! coordinator's switch makes; this prints each step. The hub runs the
//! cloud build this computer adopted for its machines (its sidecar under
//! `AURA_HOME/cloud`); a hub on another build is refreshed onto it, an
//! asleep one woken, and an old key rotated.

use std::sync::Arc;

use anyhow::Context;
use aura_app::hub_switch::{adopted_build, HubSwitch};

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
    let home = super::aura_home()?.join("cloud");
    let build = tokio::task::spawn_blocking(move || adopted_build(&home))
        .await
        .context("reading the adopted cloud build")?
        .map_err(|why| anyhow::anyhow!("your cloud hub needs a build to run: {why}"))?;
    println!(
        "Your cloud hub runs aura {}, the cloud build your members run.",
        build.build
    );
    // Asked even when the hub runs: aura-api then installs this build,
    // wakes the hub or rotates its key when due, and otherwise changes
    // nothing.
    let switch = HubSwitch::for_user(auth);
    println!("Making or refreshing your cloud hub in Aura's boxd account; a new one takes a few minutes.");
    let on_line = |line: String| println!("- {line}");
    let made = switch.make(&build, &on_line).await.map_err(|why| {
        anyhow::anyhow!("your cloud hub wasn't made: {why}. Run this again to retry")
    })?;
    println!("{}", made.describe());
    Ok(())
}
