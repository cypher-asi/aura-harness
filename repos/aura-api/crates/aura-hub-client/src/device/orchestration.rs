//! A desktop's explicit Cloud selection delegates to the current hub key.
//! Read-only status checks and routine grant renewals never opt a device in.
use super::{grant_of, DeviceApi, GrantView, HubApiError, Jwk};
use crate::client::{AGENT_LAUNCH, RUNNER_FOLLOW};
use reqwest::Method;
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

impl DeviceApi {
    /// Enable orchestration for a cloud hub that the device just activated
    /// or selected. Extend first to check liveness, refresh the ordinary
    /// scopes and reuse the current public key. A configured hub needs no
    /// new grant. A failed extension never falls back to a new grant.
    ///
    /// # Errors
    /// A revoked, expired or replaced grant, an unavailable API or refusal.
    pub async fn ensure_orchestration(
        &self,
        zid: &str,
        hub_id: &str,
    ) -> Result<GrantView, HubApiError> {
        let answer = self.extend_answer(zid, hub_id).await?;
        let (previous, key) = current(&answer, hub_id)?;
        if enabled(&previous) {
            return Ok(previous);
        }
        let grant = self.orchestrate(zid, hub_id, &key).await?;
        if grant.user != previous.user || grant.jkt != previous.jkt {
            return Err(HubApiError::Malformed("cloud hub identity changed".into()));
        }
        Ok(grant)
    }

    /// Read the public key of an existing grant. Private keys stay on the hub.
    ///
    /// # Errors
    /// The grant is missing, the request failed or its binding is invalid.
    pub async fn granted_key(&self, zid: &str, hub_id: &str) -> Result<Jwk, HubApiError> {
        let path = format!("/v1/hub/grants/{hub_id}");
        let answer = self.call(zid, Method::GET, &path, None).await?;
        current(&answer, hub_id).map(|(_, key)| key)
    }

    /// Delegate agent placement and existing runner access to the current cloud key.
    ///
    /// # Errors
    /// Requires a fresh device sign-in, the existing live key and both scopes.
    pub async fn orchestrate(
        &self,
        zid: &str,
        hub_id: &str,
        key: &Jwk,
    ) -> Result<GrantView, HubApiError> {
        let body = json!({ "hub_id": hub_id, "public_key": key });
        let answer = self
            .call(zid, Method::POST, "/v1/hub/grants/orchestrate", Some(&body))
            .await?;
        let (grant, returned) = current(&answer, hub_id)?;
        if &returned != key || !enabled(&grant) {
            return Err(HubApiError::Malformed(
                "cloud orchestration grant not confirmed".into(),
            ));
        }
        Ok(grant)
    }
}

fn current(body: &Value, hub_id: &str) -> Result<(GrantView, Jwk), HubApiError> {
    let grant = grant_of(body)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| HubApiError::Malformed("invalid device clock".into()))?;
    if grant.hub_id != hub_id
        || grant.user.is_empty()
        || grant.jkt.is_empty()
        || grant.revoked_at_ms.is_some()
        || u128::try_from(grant.expires_at_ms).unwrap_or_default() <= now.as_millis()
    {
        return Err(HubApiError::Malformed(
            "no current grant for this hub".into(),
        ));
    }
    let key = serde_json::from_value(body["grant"]["public_key"].clone())
        .map_err(|_| HubApiError::Malformed("missing cloud hub key".into()))?;
    Ok((grant, key))
}

fn enabled(grant: &GrantView) -> bool {
    [AGENT_LAUNCH, RUNNER_FOLLOW, "hub:github"]
        .iter()
        .all(|scope| grant.scopes.iter().any(|s| s == scope))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply() -> Value {
        let key = crate::HubKey::from_seed(&[7; 32]);
        json!({"grant": {
            "hub_id": "cloud", "user": "u", "jkt": key.thumbprint(),
            "public_key": key.jwk(), "expires_at_ms": i64::MAX,
            "scopes": ["hub:github", AGENT_LAUNCH, RUNNER_FOLLOW]
        }})
    }

    #[test]
    fn only_a_complete_grant_can_skip_orchestration() {
        let (mut grant, _) = current(&reply(), "cloud").unwrap();
        assert!(enabled(&grant));
        for index in 0..grant.scopes.len() {
            grant.scopes[index].push_str("-other");
            assert!(!enabled(&grant));
            grant.scopes[index] = grant.scopes[index].trim_end_matches("-other").into();
        }
    }

    #[test]
    fn an_old_or_unbound_grant_cannot_enable_orchestration() {
        assert!(current(&reply(), "different").is_err());
        for (field, value) in [
            ("revoked_at_ms", json!(1)),
            ("expires_at_ms", json!(1)),
            ("public_key", Value::Null),
            ("user", json!("")),
            ("jkt", json!("")),
        ] {
            let mut bad = reply();
            bad["grant"][field] = value;
            assert!(current(&bad, "cloud").is_err(), "{field}");
        }
    }
}
