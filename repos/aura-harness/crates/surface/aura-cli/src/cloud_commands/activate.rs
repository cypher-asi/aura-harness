//! `aura cloud activate`: make, finish or refresh the user's cloud hub
//! (`docs/aura-in-the-cloud.md` P6a-3), printing each step.

use std::io::{IsTerminal, Read};

use anyhow::Context;
use aura_app::hub_activate::{
    activate_with, describe, ActivationStep, KeySource, TerminalConfirm,
};
use aura_config::BoxdApiKey;

/// Most bytes a key read from stdin may have.
const MAX_KEY_BYTES: u64 = 4096;

/// Run the activation, the hub's key minted with an admin key from stdin
/// (`admin_key_stdin`), given from stdin (`hub_key_stdin`), or minted
/// with this computer's own key. What the review names is confirmed
/// unasked with `yes`, else at a prompt.
///
/// # Errors
/// What was missing, or the step that stopped and why.
pub(super) async fn activate(
    admin_key_stdin: bool,
    hub_key_stdin: bool,
    yes: bool,
) -> anyhow::Result<()> {
    let key = match (admin_key_stdin, hub_key_stdin) {
        (true, _) => KeySource::Admin(read_key("an org admin's boxd key")?),
        (false, true) => KeySource::HandMinted(read_key("the hub's org-kind boxd key")?),
        (false, false) => KeySource::Device,
    };
    let (config, _) = super::resolved_config().await?;
    let auth = aura_auth::AuthManager::new().context("loading sign-in state")?;
    let zid = auth
        .zid_access_token(super::hub_grant::FRESH_MARGIN_SECS)
        .await
        .context("renewing the zID sign-in")?
        .context("sign in with zID first (aura login)")?;
    let cloud_home = super::aura_home()?.join("cloud");
    println!("Activating your cloud hub on boxd. Each step stops the run if it fails.");
    let on_step = |step: ActivationStep| println!("- {}", step.describe());
    let confirm = TerminalConfirm { yes };
    let done = activate_with(&config, &zid, &cloud_home, key, &confirm, &on_step).await?;
    println!("{}", describe(&done));
    Ok(())
}

/// A boxd key from stdin: asked for without echo at a terminal, else read
/// from the pipe. Never printed.
fn read_key(what: &str) -> anyhow::Result<BoxdApiKey> {
    let raw = if std::io::stdin().is_terminal() {
        rpassword::prompt_password(format!("Paste {what} (not shown): "))
            .context("reading the key")?
    } else {
        let mut raw = String::new();
        std::io::stdin()
            .take(MAX_KEY_BYTES)
            .read_to_string(&mut raw)
            .context("reading the key from stdin")?;
        raw
    };
    let key = BoxdApiKey::new(raw.trim());
    anyhow::ensure!(
        key.looks_valid(),
        "{what} from stdin doesn't look like a boxd key (they start with `{}`)",
        aura_config::cloud::BOXD_API_KEY_PREFIX
    );
    Ok(key)
}
