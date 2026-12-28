//! The node on a launched machine, through boxd's exec: its health, its
//! start (with the binary checked against the pinned release), and its
//! claim. Only fixed scripts run; the one value put in a script, the
//! release digest, is checked to be 64 hex first.

use super::provider::fault;
use crate::cloud_hubs::{Boxd, ExecOut};
use crate::routes::fleet::{restored_node, NodeRole, RELEASE_MISMATCH};
use aura_launch::provider::{Fault, NodeAnswer, NodeClaim, NodeStart, ProviderError};
use aura_launch::vm::NODE_HEALTH;
use aura_launch::wire::messages::{ProviderOp, ProviderStatus};
use aura_launch::wire::MaskedTail;
use serde_json::json;
use std::time::Duration;

/// The longest claim answer read.
const MAX_ANSWER: usize = 16 * 1024;

/// How long a claimed node takes its token: the day the app's fleet counts
/// on (`NODE_TOKEN_LIFE` in aura-engine-cloud), which renews it after
/// twenty hours through `POST /v1/cloud/launches/claim`. An hour, as it
/// was, cut every machine off from its app an hour after launch.
const CLAIM_LIFE_SECS: u64 = 24 * 60 * 60;

const CLAIM: &str = "AURA_DATA_DIR=/var/lib/aura /usr/local/bin/aura node claim --stdin";

// Older running guests have the same claim socket and HTTP listener but
// no aura-node.service. Requiring systemd here strands their existing work.
// New launches still use NODE_HEALTH and install the supervised service.
const CLAIM_READY: &str = "test -S /var/lib/aura/node.sock && \
    curl -q -fsS --noproxy '*' --max-time 1 http://127.0.0.1:8080/health >/dev/null";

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
    Ok(exec(boxd, instance, NODE_HEALTH, None, 3).await?.success())
}

pub(super) async fn claim_ready(boxd: &dyn Boxd, instance: &str) -> Result<bool, ProviderError> {
    Ok(exec(boxd, instance, CLAIM_READY, None, 3).await?.success())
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
    let script = restored_node(sha256, NodeRole::Agent);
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
    match decode_claim(&out) {
        Ok(answer) => Ok(Some(answer)),
        Err(reason) => {
            // Neither stream nor the JSON error is safe to log; the exit
            // status is a number, and tells a refused claim from a crash.
            tracing::warn!(vm = %claim.node_id, ?reason, exit_code = out.exit_code, "node claim produced no usable receipt");
            Ok(None)
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum ReceiptError {
    CommandFailed,
    Empty,
    Oversized,
    Undecodable,
}

fn decode_claim(out: &ExecOut) -> Result<NodeAnswer, ReceiptError> {
    if !out.success() {
        return Err(ReceiptError::CommandFailed);
    }
    if out.stdout.is_empty() {
        return Err(ReceiptError::Empty);
    }
    if out.stdout.len() > MAX_ANSWER {
        return Err(ReceiptError::Oversized);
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
        return Err(ReceiptError::Undecodable);
    };
    Ok(NodeAnswer {
        node_id: answer.node_id,
        build: answer.build,
        port: answer.port,
        protocol: answer.protocol,
        sealed: answer.sealed,
        tools: answer.tools,
        features: answer.features,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn existing_nodes_can_answer_without_a_systemd_unit() {
        let boxd = crate::cloud_hubs::fake::FakeBoxd::new();
        let _ = claim_ready(&boxd, "fake:1").await;
        let calls = boxd.calls();
        let [probe] = calls.as_slice() else {
            panic!("expected a single probe")
        };
        assert!(probe.contains("test -S /var/lib/aura/node.sock &&"));
        assert!(probe.contains("http://127.0.0.1:8080/health"));
        assert!(!probe.contains("systemctl"));
        assert!(!probe.contains("--stdin"));
        assert!(NODE_HEALTH.contains("systemctl is-active"));
    }

    #[test]
    fn claim_stdout_is_one_complete_node_receipt() {
        let mut out = ExecOut {
            stdout: br#"{"node_id":"aura-vm-0123456789abcdef0123456789abcdef","port":8080,"sealed":0,"protocol":2,"tools":["git_commit","git_push","git_commit_push","git_ship","git_start_task","git_checkpoint"],"build":"67a3470daf360a6d","features":["turn_input","upload_parts"]}
"#.to_vec(),
            stderr: b"plans with a placeholder: 1 of 1\n".to_vec(),
            exit_code: 0,
        };
        let answer = decode_claim(&out).unwrap();
        assert_eq!(answer.tools.len(), 6);
        assert_eq!(answer.features, ["turn_input", "upload_parts"]);
        out.exit_code = 1;
        assert_eq!(decode_claim(&out), Err(ReceiptError::CommandFailed));
        out.exit_code = 0;
        out.stdout.extend_from_slice(b"private value");
        assert_eq!(decode_claim(&out), Err(ReceiptError::Undecodable));
        out.stdout = br#"{"node_id":"vm","port":8080,"sealed":0,"protocol":2}"#.to_vec();
        assert_eq!(decode_claim(&out), Err(ReceiptError::Undecodable));
        out.stdout.clear();
        assert_eq!(decode_claim(&out), Err(ReceiptError::Empty));
        out.stdout.resize(MAX_ANSWER + 1, b' ');
        assert_eq!(decode_claim(&out), Err(ReceiptError::Oversized));
    }
}
