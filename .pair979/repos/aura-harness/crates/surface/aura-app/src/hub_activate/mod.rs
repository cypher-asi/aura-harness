//! What is left of the device's side of a cloud hub, now that aura-api
//! makes the hub ([`crate::hub_switch`]): reading the hub's key as
//! `aura hub key` prints it (`aura cloud grant-hub`), and the user's hub
//! as aura-api's `hubs` row has it.

use aura_hub_client::Jwk;

/// The user's hub as aura-api's `hubs` row has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubRow {
    /// Its id.
    pub hub_id: String,
    /// `activating`, `active`, `moving` or `retired`.
    pub state: String,
    /// The boxd machine a cloud hub runs on; `None` for a local hub.
    pub machine: Option<String>,
}

impl HubRow {
    /// Whether it is a cloud hub that runs: active, on a machine. An
    /// `activating` row is a make that hasn't finished, or a hub that
    /// hasn't said it is up yet.
    #[must_use]
    pub fn is_running_cloud_hub(&self) -> bool {
        self.state == "active" && self.machine.as_deref().is_some_and(|m| !m.is_empty())
    }
}

/// The key as `aura hub key` prints it (`{"jwk":..,"jkt":..}`), or the
/// JWK alone.
///
/// # Errors
/// When it isn't JSON or isn't an Ed25519 JWK.
pub fn parse_hub_key(raw: &str) -> Result<Jwk, String> {
    let value: serde_json::Value =
        serde_json::from_str(raw.trim()).map_err(|_| "the key is not JSON".to_string())?;
    let jwk = value.get("jwk").cloned().unwrap_or(value);
    serde_json::from_value(jwk).map_err(|_| "the key is not an Ed25519 JWK".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hub_key_reads_whole_or_as_its_jwk() {
        let jwk = r#"{"kty":"OKP","crv":"Ed25519","x":"abc"}"#;
        let whole = format!(r#"{{"jwk":{jwk},"jkt":"t"}}"#);
        assert_eq!(parse_hub_key(jwk).expect("jwk").x, "abc");
        assert_eq!(parse_hub_key(&whole).expect("whole").x, "abc");
        assert!(parse_hub_key(r#"{"jwk":1}"#).is_err());
    }

    #[test]
    fn only_an_active_row_on_a_machine_is_a_running_cloud_hub() {
        let row = |state: &str, machine: Option<&str>| HubRow {
            hub_id: "h1".into(),
            state: state.into(),
            machine: machine.map(str::to_string),
        };
        assert!(row("active", Some("aura-hub-u1")).is_running_cloud_hub());
        assert!(!row("activating", Some("aura-hub-u1")).is_running_cloud_hub());
        assert!(!row("active", None).is_running_cloud_hub());
        assert!(!row("active", Some("")).is_running_cloud_hub());
    }
}
