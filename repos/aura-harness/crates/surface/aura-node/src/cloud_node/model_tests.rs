use super::*;
use aura_core_auth::{CredentialResolver, ProviderKind};
#[cfg(unix)]
#[tokio::test]
async fn model_socket_replaces_only_plans_for_the_current_identity() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = claim_socket_path(dir.path());
    let node = CloudNode::new(&NodeConfig {
        cloud_node: true,
        workspace: Some(dir.path().to_owned()),
        ..NodeConfig::default()
    });
    let plans = Arc::new(PlanResolver::default());
    node.attach_plans(Arc::clone(&plans));
    let server = tokio::spawn(serve_claims(Arc::clone(&node), path.clone(), 8080));
    for _ in 0..50 {
        if path.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let agent = AgentId::new([7; 32]);
    for id in [
        "aura-vm-0123abcd4567ef890123456789abcdef",
        "aura-vm-0123abcd4567ef890123456789abcdef-2",
        "aura-agent-install-member",
    ] {
        check_identity(&node, &plans, &path, dir.path(), agent, id).await;
    }
    server.abort();
}

async fn check_identity(
    node: &CloudNode,
    plans: &PlanResolver,
    path: &Path,
    workspace: &Path,
    agent: AgentId,
    id: &str,
) {
    let mut grant = claim(vec![agent.to_hex()]);
    grant.node_id = id.into();
    grant.owner = Some("0123abcd".into());
    grant.git = Some(git_claim(None));
    let update = serde_json::json!({
        "node_id": id, "owner": "0123abcd", "revision": 5,
        "plans": [{"provider": "claude", "env": "AURA_0123ABCD_INST01_CLAUDE"}]
    });
    let bytes = update.to_string();
    let lookup = |_: &str| Some("bxds_new".to_owned());
    // Unclaimed on the first iteration, then bound to a different machine.
    assert!(send_model_claim(path, bytes.as_bytes(), lookup)
        .await
        .is_err());
    node.apply_claim(grant.clone(), 8080);
    assert!(node.accepts_model_revision(None));
    assert!(node.accepts_model_revision(Some(0)));
    let revision = send_model_claim(path, bytes.as_bytes(), lookup)
        .await
        .expect("model update");
    assert_eq!(revision, 5);
    let before_renewal = plans.routes_generation();
    grant.node_token = "renewed-token-0123456789".into();
    node.apply_claim(grant.clone(), 8080);
    assert_eq!(plans.routes_generation(), before_renewal);
    assert!(node.accepts_model_revision(Some(5)));
    for mismatch in [None, Some(0), Some(4), Some(6)] {
        assert!(!node.accepts_model_revision(mismatch));
    }
    let credential = plans
        .inference_credential(ProviderKind::Claude)
        .await
        .expect("new route");
    assert_eq!(credential.bearer, "bxds_new");
    assert_eq!(node.workspace(), Some(workspace));
    assert_eq!(node.git_branch(), Some("aura/reviewer-re36".into()));
    assert!(node.is_sealed(&agent));
    assert_eq!(
        node.authorize(&bearer(&grant.node_token), "/v1/host"),
        Ok(Caller::Hub)
    );
    check_replay(node, plans, path, grant, update).await;
}

async fn check_replay(
    node: &CloudNode,
    plans: &PlanResolver,
    path: &Path,
    grant: NodeClaim,
    mut update: serde_json::Value,
) {
    let lookup = |_: &str| Some("bxds_new".to_owned());
    let bytes = update.to_string();
    let generation = plans.routes_generation();
    update["plans"] = serde_json::json!([]);
    for (owner, revision) in [("0123abcd", 4), ("0123abcd", 5), ("wrong", 6)] {
        update["owner"] = owner.into();
        update["revision"] = revision.into();
        assert!(
            send_model_claim(path, update.to_string().as_bytes(), lookup)
                .await
                .is_err()
        );
    }
    assert_eq!(plans.routes_generation(), generation);
    update["owner"] = "0123abcd".into();
    send_model_claim(path, update.to_string().as_bytes(), lookup)
        .await
        .expect("clear routes");
    assert!(plans
        .inference_credential(ProviderKind::Claude)
        .await
        .is_err());
    node.apply_claim(grant, 8080);
    assert!(send_model_claim(path, bytes.as_bytes(), lookup)
        .await
        .is_err());
}
