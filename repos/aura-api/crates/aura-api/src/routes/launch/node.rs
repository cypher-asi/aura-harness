//! The node on a launched machine, through boxd's exec: its health, its
//! start (with the binary checked against the pinned release), and its
//! claim. Only fixed scripts run; the one value put in a script, the
//! release digest, is checked to be 64 hex first.

use super::provider::fault;
use crate::cloud_hubs::{Boxd, ExecOut};
use aura_launch::provider::{Fault, NodeAnswer, NodeClaim, NodeStart, ProviderError};
use aura_launch::wire::messages::{ProviderOp, ProviderStatus};
use aura_launch::wire::MaskedTail;
use serde_json::json;
use std::time::Duration;

/// The start script's exit code when the binary is not the release.
const RELEASE_MISMATCH: i32 = 97;
/// The longest claim answer read.
const MAX_ANSWER: usize = 16 * 1024;

/// How long a claimed node takes its token: the day the app's fleet counts
/// on (`NODE_TOKEN_LIFE` in aura-engine-cloud), which renews it after
/// twenty hours through `POST /v1/cloud/launches/claim`. An hour, as it
/// was, cut every machine off from its app an hour after launch.
const CLAIM_LIFE_SECS: u64 = 24 * 60 * 60;

const HEALTH: &str = "curl -q -fsS --max-time 2 http://127.0.0.1:8080/health >/dev/null";
const CLAIM: &str = "AURA_DATA_DIR=/var/lib/aura /usr/local/bin/aura node claim --stdin";

async fn exec(
    boxd: &dyn Boxd,
    instance: &str,
    command: &str,
    stdin: Option<Vec<u8>>,
    secs: u64,
) -> Result<ExecOut, ProviderError> {
    boxd.exec(instance, command, stdin, Duration::from_secs(secs))
        .await
        .map_err(|error| ProviderError::new(ProviderOp::Exec, fault(&error)))
}

pub(super) async fn health(boxd: &dyn Boxd, instance: &str) -> Result<bool, ProviderError> {
    Ok(exec(boxd, instance, HEALTH, None, 3).await?.success())
}

pub(super) async fn start(
    boxd: &dyn Boxd,
    instance: &str,
    sha256: &str,
) -> Result<NodeStart, ProviderError> {
    if !crate::config::is_sha256(sha256) {
        return Err(ProviderError::new(
            ProviderOp::Exec,
            Fault::Refused(ProviderStatus::InvalidArgument),
        ));
    }
    let script = format!(
        "set -u\numask 077\necho '{sha256}  /usr/local/bin/aura' | sha256sum -c --status || exit {RELEASE_MISMATCH}\nif ( {} ); then exit 0; fi\ncode=$?\ntail -n 20 /var/lib/aura/node.log 2>/dev/null\nexit $code",
        crate::routes::fleet::run_node("0.0.0.0")
    );
    let out = exec(boxd, instance, &script, None, 20).await?;
    let mut output = String::from_utf8_lossy(&out.stdout).into_owned();
    output.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok(NodeStart {
        exit_code: Some(out.exit_code),
        release_mismatch: out.exit_code == RELEASE_MISMATCH,
        log: MaskedTail::from_output(&output),
    })
}

/// The node's answer to `claim`; `None` when it refused or answered with
/// something unreadable. Never forwards node output beyond its fields.
pub(super) async fn claim(
    boxd: &dyn Boxd,
    instance: &str,
    claim: &NodeClaim,
) -> Result<Option<NodeAnswer>, ProviderError> {
    let mut input = json!({
        "node_id": claim.node_id,
        "node_token": claim.node_token.reveal(),
        "mesh_token": claim.mesh_token,
        "owner": claim.owner,
        "public_url": claim.public_url,
        "role": "agent",
        "expires_in_secs": CLAIM_LIFE_SECS,
    });
    if !claim.plans.is_empty() {
        input["plans"] = serde_json::Value::Array(claim.plans.clone());
    }
    let out = exec(
        boxd,
        instance,
        CLAIM,
        Some(input.to_string().into_bytes()),
        5,
    )
    .await?;
    if !out.success() || out.stdout.len() > MAX_ANSWER {
        return Ok(None);
    }
    #[derive(serde::Deserialize)]
    struct Answer {
        node_id: String,
        build: String,
        port: u16,
        protocol: u32,
        sealed: u64,
        #[serde(default)]
        tools: Vec<String>,
        #[serde(default)]
        features: Vec<String>,
    }
    let Ok(answer) = serde_json::from_slice::<Answer>(&out.stdout) else {
        return Ok(None);
    };
    Ok(Some(NodeAnswer {
        node_id: answer.node_id,
        build: answer.build,
        port: answer.port,
        protocol: answer.protocol,
        sealed: answer.sealed,
        tools: answer.tools,
        features: answer.features,
    }))
}
