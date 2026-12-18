//! A launch end to end with a real node: the client's launch driver
//! against aura-launch's router over its fake provider, with the
//! in-process aura-node answering health and claim, so the node's real
//! claim code takes the client's own token (`docs/cloud-boot/testing.md`).

use std::sync::Arc;

use async_trait::async_trait;
use aura_auth::{AuthManager, Vault, ZidIdentity};
use aura_core_auth::ZidSession;
use aura_core_protocol::cloud::NodeClaim as CoreClaim;
use aura_launch::fake::{FakeBackend, NodeHandler, BASE, TOKEN};
use aura_launch::provider::{NodeAnswer, NodeClaim, NodeStart, Vm};
use aura_launch::wire::MaskedTail;

use super::super::test_node::TestNode;

const AGENT: &str = "1a2b3c4d1a2b3c4d1a2b3c4d1a2b3c4d1a2b3c4d1a2b3c4d1a2b3c4d1a2b3c4d";
/// The port a claimed node answers, which launch checks.
const NODE_PORT: u16 = 8080;

/// The real node behind every fake machine.
struct RealNode(Arc<TestNode>);

fn core_claim(node_id: &str, token: &str, mesh: &str, url: Option<String>) -> CoreClaim {
    CoreClaim {
        vault_env: Vec::new(),
        node_id: node_id.into(),
        node_token: token.into(),
        mesh_token: mesh.into(),
        role: None,
        expires_in_secs: None,
        seal: Vec::new(),
        owner: None,
        plans: Vec::new(),
        git: None,
        public_url: url,
    }
}

#[async_trait]
impl NodeHandler for RealNode {
    async fn health(&self, _vm: &Vm) -> bool {
        self.0.client("unclaimed").healthy().await
    }

    async fn start(&self, _vm: &Vm, _sha256: &str) -> NodeStart {
        NodeStart {
            exit_code: Some(0),
            release_mismatch: false,
            log: MaskedTail::default(),
        }
    }

    async fn claim(&self, _vm: &Vm, claim: &NodeClaim) -> Option<NodeAnswer> {
        let token = claim.node_token.reveal();
        let core = core_claim(
            &claim.node_id,
            &token,
            &claim.mesh_token,
            Some(claim.public_url.clone()),
        );
        let claimed = self.0.apply(core, NODE_PORT);
        Some(NodeAnswer {
            node_id: claimed.node_id,
            build: claimed.build.unwrap_or_default(),
            port: claimed.port,
            protocol: claimed.protocol,
            sealed: u64::try_from(claimed.sealed).unwrap_or(u64::MAX),
            tools: claimed.tools,
            features: claimed.features,
        })
    }
}

/// A sign-in for the fake backend, in its own folder.
fn signed_in(dir: &tempfile::TempDir) -> Arc<AuthManager> {
    let auth = AuthManager::with_identity(
        Vault::files_at(dir.path()),
        Arc::new(ZidIdentity::new().unwrap()),
    );
    auth.vault()
        .save_zid_session(&ZidSession {
            access_token: TOKEN.into(),
            refresh_token: "unused".into(),
            session_id: "session".into(),
            machine_id: "machine".into(),
            identity_id: "fixture".into(),
            email: "fixture@example.invalid".into(),
            expires_at: chrono::Utc::now() + chrono::Duration::hours(1),
            created_at: chrono::Utc::now(),
        })
        .unwrap();
    Arc::new(auth)
}

#[tokio::test]
async fn a_launch_claims_a_real_node_with_the_clients_token() {
    let node_dir = tempfile::tempdir().unwrap();
    let node = Arc::new(TestNode::serve(node_dir.path(), "ok").await);
    // The release pins the build the real node reports.
    let build = node
        .apply(
            core_claim(BASE, &"0".repeat(64), "mesh-token-for-tests-0123", None),
            NODE_PORT,
        )
        .build
        .expect("the node reports its build");
    let backend = Arc::new(FakeBackend::with_node(
        Arc::new(RealNode(Arc::clone(&node))),
        &build,
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let router = backend.router();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let auth_dir = tempfile::tempdir().unwrap();
    let slot = aura_engine_cloud::smoke::launch_at(
        &origin,
        signed_in(&auth_dir),
        BASE,
        AGENT,
        "0123abcd",
        "desktop",
    )
    .await
    .unwrap();
    assert_eq!(slot.claimed.node_id, BASE);
    assert_eq!(slot.claimed.build.as_deref(), Some(build.as_str()));
    // The node took the client's token: an authenticated call succeeds
    // with it, and fails with the token of the earlier claim.
    let token = slot.node_token.expose().to_owned();
    assert!(node.client(&token).host().await.is_ok());
    assert!(node.client(&"0".repeat(64)).host().await.is_err());
}
