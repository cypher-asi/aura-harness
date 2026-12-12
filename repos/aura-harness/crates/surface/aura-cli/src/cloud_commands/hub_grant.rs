//! `aura cloud grant-hub`: a device grants its user's cloud hub's own key
//! (`docs/cloud-isolation.md` I3), so the hub calls aura-api with hub
//! tokens and needs no zID session of its own.

use anyhow::Context;
use aura_hub_client::{DeviceApi, Jwk};

/// How far ahead the zID token is renewed before a grant: aura-api takes
/// a grant only from a sign-in under 10 minutes old, and a token renewed
/// when it has under 5.5 of its 15 minutes left is at most 9.5 old.
const FRESH_MARGIN_SECS: i64 = 330;

/// Grant the user's live hub the key `key` (`aura hub key`'s JSON or its
/// `jwk`), and print what the hub keeps (`aura hub granted`).
///
/// # Errors
/// Signed out, no hub, a key that isn't one, or aura-api refused.
pub(super) async fn grant_hub(key: &str) -> anyhow::Result<()> {
    let jwk = parse_key(key)?;
    let auth = aura_auth::AuthManager::new().context("loading sign-in state")?;
    let zid = auth
        .zid_access_token(FRESH_MARGIN_SECS)
        .await
        .context("renewing the zID sign-in")?
        .context("sign in with zID first (aura login)")?;
    let origin = aura_config::aura_api_env::aura_api_origin();
    let api = DeviceApi::new(&origin, aura_hub_client::TIMEOUT)?;
    let hub = api
        .hub(&zid)
        .await?
        .context("you have no hub registered with aura-api yet")?;
    let grant = api.grant(&zid, &hub.hub_id, &jwk).await?;
    let granted = serde_json::json!({
        "api": origin, "hub_id": grant.hub_id, "user": grant.user,
        "jkt": grant.jkt, "expires_at_ms": grant.expires_at_ms,
    });
    println!("{granted}");
    Ok(())
}

/// The key as `aura hub key` prints it (`{"jwk":..,"jkt":..}`) or the JWK
/// alone.
fn parse_key(raw: &str) -> anyhow::Result<Jwk> {
    let value: serde_json::Value =
        serde_json::from_str(raw.trim()).context("the key is not JSON")?;
    let jwk = value.get("jwk").cloned().unwrap_or(value);
    serde_json::from_value(jwk).context("the key is not an Ed25519 JWK")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_reads_whole_or_as_its_jwk() {
        let jwk = r#"{"kty":"OKP","crv":"Ed25519","x":"abc"}"#;
        let whole = format!(r#"{{"jwk":{jwk},"jkt":"t"}}"#);
        assert_eq!(parse_key(jwk).unwrap().x, "abc");
        assert_eq!(parse_key(&whole).unwrap().x, "abc");
        assert!(parse_key("not json").is_err());
        assert!(parse_key(r#"{"jwk":1}"#).is_err());
    }
}
