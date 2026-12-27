//! `aura cloud grant-hub`: a device grants its user's cloud hub's own key
//! (`docs/cloud-isolation.md` I3), so the hub calls aura-api with hub
//! tokens and needs no ZID session of its own.

use anyhow::Context;
use aura_hub_client::DeviceApi;

/// How far ahead the ZID token is renewed before a grant: aura-api takes
/// a grant only from a sign-in under 10 minutes old, and a token renewed
/// when it has under 5.5 of its 15 minutes left is at most 9.5 old.
pub(super) const FRESH_MARGIN_SECS: i64 = 330;

/// Grant the user's live hub the key `key` (`aura hub key`'s JSON or its
/// `jwk`), and print what the hub keeps (`aura hub granted`).
///
/// # Errors
/// Signed out, no hub, a key that isn't one, or aura-api refused.
pub(super) async fn grant_hub(key: Option<&str>, orchestrate: bool) -> anyhow::Result<()> {
    let key = key
        .map(aura_app::hub_activate::parse_hub_key)
        .transpose()
        .map_err(anyhow::Error::msg)?;
    let auth = aura_auth::AuthManager::new().context("loading sign-in state")?;
    let zid = auth
        .zid_access_token(FRESH_MARGIN_SECS)
        .await
        .context("renewing the ZID sign-in")?
        .context("sign in with ZID first (aura login)")?;
    let origin = aura_config::aura_api_env::aura_api_origin();
    let api = DeviceApi::new(&origin, aura_hub_client::TIMEOUT)?;
    let hub = api
        .hub(&zid)
        .await?
        .context("you have no hub registered with aura-api yet")?;
    let jwk = match key {
        Some(key) => key,
        None if orchestrate => api.granted_key(&zid, &hub.hub_id).await?,
        None => anyhow::bail!("--key is required when creating a grant"),
    };
    let grant = if orchestrate {
        api.orchestrate(&zid, &hub.hub_id, &jwk).await?
    } else {
        api.grant(&zid, &hub.hub_id, &jwk).await?
    };
    let granted = serde_json::json!({
        "api": origin, "hub_id": grant.hub_id, "user": grant.user,
        "jkt": grant.jkt, "scopes": grant.scopes, "expires_at_ms": grant.expires_at_ms,
    });
    println!("{granted}");
    Ok(())
}
