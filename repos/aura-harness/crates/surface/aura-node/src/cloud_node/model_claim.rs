//! Plan-only updates on the private claim socket. Never send a partial
//! NodeClaim: the non-JSON prefix makes older listeners fail closed.

use super::{plans::is_placeholder, send_claim, MAX_CLAIM_BYTES};
use anyhow::{ensure, Context};
use aura_core_protocol::cloud::PlanTemplate;
use aura_engine_cloud::names::is_plan_secret_of;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub(super) const PREFIX: &[u8] = b"model-only-v1\n";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ModelClaim {
    node_id: String,
    owner: String,
    revision: u64,
    plans: Vec<PlanTemplate>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Applied {
    revision: u64,
}

fn parse(input: &[u8]) -> anyhow::Result<ModelClaim> {
    // Serde also accepts positional arrays for structs; require an object.
    ensure!(
        input.trim_ascii_start().starts_with(b"{"),
        "bad model claim"
    );
    let claim: ModelClaim = serde_json::from_slice(input).context("parsing model claim")?;
    ensure!(
        !claim.node_id.trim().is_empty() && !claim.owner.trim().is_empty(),
        "missing model claim identity"
    );
    for plan in &claim.plans {
        ensure!(
            is_plan_secret_of(&plan.env, &claim.owner)
                && plan
                    .env
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "not the owner's plan secret"
        );
    }
    Ok(claim)
}

fn frame(input: &[u8], lookup: impl Fn(&str) -> Option<String>) -> anyhow::Result<(Vec<u8>, u64)> {
    let mut claim = parse(input)?;
    for plan in &mut claim.plans {
        ensure!(plan.placeholder.is_none(), "unexpected plan placeholder");
        let value = lookup(&plan.env).context("missing plan placeholder")?;
        ensure!(is_placeholder(&value), "invalid plan placeholder");
        plan.placeholder = Some(value);
    }
    let mut bytes = PREFIX.to_vec();
    serde_json::to_writer(&mut bytes, &claim)?;
    ensure!(bytes.len() <= MAX_CLAIM_BYTES, "model claim too large");
    Ok((bytes, claim.revision))
}

/// Fill plan placeholders locally and return the revision the node applied.
///
/// # Errors
///
/// Fails for invalid input, missing secrets or no matching acknowledgement.
pub async fn send_model_claim(
    path: &Path,
    input: &[u8],
    lookup: impl Fn(&str) -> Option<String>,
) -> anyhow::Result<u64> {
    let (bytes, revision) = frame(input, lookup)?;
    let answer = send_claim(path, &bytes).await?;
    let applied: Applied = serde_json::from_slice(&answer).context("invalid model claim answer")?;
    ensure!(
        answer.trim_ascii_start().starts_with(b"{") && applied.revision == revision,
        "wrong model claim revision"
    );
    Ok(revision)
}

#[cfg(unix)]
impl super::CloudNode {
    pub(super) fn model_answer(&self, frame: &[u8]) -> Vec<u8> {
        frame
            .strip_prefix(PREFIX)
            .and_then(|input| self.apply_model_claim(input).ok())
            .unwrap_or_else(|| br#"{"error":"model update refused"}"#.to_vec())
    }

    fn apply_model_claim(&self, input: &[u8]) -> anyhow::Result<Vec<u8>> {
        use std::sync::PoisonError;
        use std::time::Instant;

        let update = parse(input)?;
        ensure!(
            update
                .plans
                .iter()
                .all(|p| p.placeholder.as_deref().is_some_and(is_placeholder)),
            "missing or invalid plan placeholder"
        );
        // Serialize the identity check and resolver swap with full claims.
        // Legacy machine names need not encode the authenticated owner.
        let mut current = self.claim.write().unwrap_or_else(PoisonError::into_inner);
        let claim = current.as_mut().context("node is unclaimed")?;
        ensure!(
            claim.node_id == update.node_id && claim.owner.as_ref() == Some(&update.owner),
            "model claim identity mismatch"
        );
        ensure!(
            claim.expires_at.is_none_or(|at| Instant::now() < at),
            "node claim expired"
        );
        ensure!(
            update.revision > claim.model_revision,
            "stale model revision"
        );
        let plans = self.plans.read().unwrap_or_else(PoisonError::into_inner);
        plans
            .as_ref()
            .context("no plan resolver")?
            .set(claim.owner.clone(), &update.plans);
        claim.model_revision = update.revision;
        Ok(serde_json::to_vec(&Applied {
            revision: update.revision,
        })?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_input_requires_local_placeholders_and_cannot_be_a_full_claim() {
        let mut input = serde_json::json!({
            "node_id": "aura-agent-install-member", "owner": "a11ce000", "revision": 1,
            "plans": [{"provider": "claude", "env": "AURA_A11CE000_INST01_CLAUDE"}]
        });
        let bytes = input.to_string();
        for value in [None, Some("token"), Some("bxds_"), Some("bxds_a\nb")] {
            assert!(frame(bytes.as_bytes(), |_| value.map(String::from)).is_err());
        }
        let encode = |input: &serde_json::Value| {
            frame(input.to_string().as_bytes(), |_| Some("bxds_local".into()))
        };
        let (wire, _) = encode(&input).expect("valid");
        assert!(serde_json::from_slice::<super::super::NodeClaim>(&wire).is_err());
        for field in [
            "node_token",
            "mesh_token",
            "git",
            "seal",
            "workspace",
            "other",
        ] {
            let mut extra = input.clone();
            extra[field] = true.into();
            assert!(encode(&extra).is_err());
        }
        input["plans"][0]["placeholder"] = "bxds_supplied".into();
        assert!(encode(&input).is_err());
        input["plans"][0]["placeholder"] = serde_json::Value::Null;
        input["owner"] = "b0b00000".into();
        assert!(encode(&input).is_err());
    }
}
