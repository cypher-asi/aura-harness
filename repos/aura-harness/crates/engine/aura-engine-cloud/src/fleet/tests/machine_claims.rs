//! The merge queue runner's and the build provider's claims last a day,
//! and the fleet renews them before that into the same token cell, so a
//! client made from an earlier claim keeps calling the node
//! (`docs/cloud-isolation.md` I6).

use super::*;
use crate::provider::{MachineInfo, NewMachine, VmProvider};
use aura_core_protocol::cloud::NodeRole;
use std::time::Instant;

/// A fleet over a fake boxd whose nodes take every claim, the claims
/// they took, and a running machine named `name`.
async fn fleet_claiming(
    name: &str,
) -> (
    Arc<VmFleet>,
    FakeProvider,
    Arc<Mutex<Vec<NodeClaim>>>,
    MachineInfo,
) {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    let claims = Arc::new(Mutex::new(Vec::<NodeClaim>::new()));
    let seen = Arc::clone(&claims);
    fake.on_exec(Arc::new(move |_, _, stdin| {
        let Some(claim) = stdin.and_then(|s| serde_json::from_slice::<NodeClaim>(s).ok()) else {
            return crate::provider::ExecOutput::default();
        };
        let answer = claimed(&claim, NODE_PROTOCOL);
        seen.lock().push(claim);
        answer
    }));
    let machine = fake
        .create(&NewMachine::named(name), &MachineOrigin::Fresh)
        .await
        .expect("created");
    fake.set_status(name, MachineStatus::Running);
    (fleet, fake, claims, machine)
}

/// Make every claim the fleet keeps `age` old.
fn age_claims(fleet: &VmFleet, age: Duration) {
    for claim in fleet.machine_claims.lock().values_mut() {
        claim.claimed_at = Instant::now().checked_sub(age).unwrap_or_else(Instant::now);
    }
}

#[tokio::test]
async fn a_runners_and_a_providers_claims_carry_their_role_and_a_days_life() {
    for role in [NodeRole::Runner, NodeRole::Provider] {
        let (fleet, _, claims, machine) = fleet_claiming("aura-mq-p1").await;
        let (_, token) = fleet
            .claim_machine(&machine, None, role)
            .await
            .expect("claimed");
        let claims = claims.lock();
        assert_eq!(claims[0].role, Some(role));
        assert_eq!(claims[0].expires_in_secs, Some(NODE_TOKEN_LIFE.as_secs()));
        assert_eq!(token.current().expose(), claims[0].node_token);
    }
}

#[tokio::test]
async fn a_reclaim_reaches_the_token_an_earlier_claim_gave() {
    let (fleet, _, claims, machine) = fleet_claiming("aura-mq-p1").await;
    let (_, linked) = fleet
        .claim_machine(&machine, None, NodeRole::Runner)
        .await
        .expect("claimed");
    let first = linked.current();
    let (_, again) = fleet
        .claim_machine(&machine, None, NodeRole::Runner)
        .await
        .expect("claimed again");
    assert!(again.is_same_cell(&linked), "one cell per machine");
    assert_ne!(linked.current(), first, "a new token");
    assert_eq!(
        linked.current().expose(),
        claims.lock()[1].node_token,
        "the one the node took last"
    );
}

#[tokio::test]
async fn a_failed_reclaim_keeps_the_token_the_node_still_holds() {
    let (fleet, fake, _, machine) = fleet_claiming("aura-mq-p1").await;
    let (_, linked) = fleet
        .claim_machine(&machine, None, NodeRole::Runner)
        .await
        .expect("claimed");
    let held = linked.current();
    fake.on_exec(Arc::new(|_, _, _| crate::provider::ExecOutput {
        exit_code: 1,
        stdout: Vec::new(),
        stderr: b"Error: Connection refused".to_vec(),
    }));
    assert!(fleet
        .claim_machine(&machine, None, NodeRole::Runner)
        .await
        .is_err());
    assert_eq!(linked.current(), held);
}

#[tokio::test]
async fn a_running_machines_claim_is_renewed_before_it_runs_out() {
    let (fleet, _, claims, machine) = fleet_claiming("aura-mq-p1").await;
    let git = GitClaim {
        branch: "main".into(),
        remote_url: Some("https://github.com/acme/app.git".into()),
        env: Some("AURA_GHQ_inst_acme_app".into()),
        placeholder: None,
        author_name: None,
        author_email: None,
        credit: None,
    };
    let (_, linked) = fleet
        .claim_machine(&machine, Some(git.clone()), NodeRole::Runner)
        .await
        .expect("claimed");
    assert!(
        fleet.renew_machine_claims().await.is_empty(),
        "a fresh claim stays"
    );

    age_claims(&fleet, RECLAIM_AFTER);
    assert_eq!(
        fleet.renew_machine_claims().await,
        vec![machine.name.clone()]
    );
    {
        let claims = claims.lock();
        assert_eq!(claims.len(), 2);
        assert_eq!(claims[1].role, Some(NodeRole::Runner), "the same role");
        assert_eq!(claims[1].git, Some(git), "the same git access");
        assert_eq!(linked.current().expose(), claims[1].node_token);
    }
    assert!(fleet.renew_machine_claims().await.is_empty(), "renewed");
}

#[tokio::test]
async fn a_sleeping_or_gone_machine_is_not_claimed() {
    let (fleet, fake, claims, machine) = fleet_claiming("aura-mq-p1").await;
    fleet
        .claim_machine(&machine, None, NodeRole::Provider)
        .await
        .expect("claimed");
    age_claims(&fleet, RECLAIM_AFTER);

    fake.set_status(&machine.name, MachineStatus::Standby);
    assert!(fleet.renew_machine_claims().await.is_empty());
    assert_eq!(
        fleet.machine_claims.lock().len(),
        1,
        "standby keeps its node"
    );

    fake.set_status(&machine.name, MachineStatus::Hibernated);
    assert!(fleet.renew_machine_claims().await.is_empty());
    assert!(
        fleet.machine_claims.lock().is_empty(),
        "its node's claim ended with the node; its next start claims it"
    );

    fake.set_status(&machine.name, MachineStatus::Running);
    fleet
        .claim_machine(&machine, None, NodeRole::Provider)
        .await
        .expect("claimed at its start");
    age_claims(&fleet, RECLAIM_AFTER);
    fake.destroy(&machine.name).await.expect("destroyed");
    assert!(fleet.renew_machine_claims().await.is_empty());
    assert!(fleet.machine_claims.lock().is_empty(), "forgotten");
    assert_eq!(claims.lock().len(), 2, "never woken to be claimed");
}

/// A node at a local address whose `POST /v1/queue/release` opens only to
/// the token of the latest claim in `claims`, as a node does.
async fn node_taking(claims: Arc<Mutex<Vec<NodeClaim>>>) -> String {
    let app = axum::Router::new().route(
        "/v1/queue/release",
        axum::routing::post(move |headers: axum::http::HeaderMap| {
            let latest = claims.lock().last().map(|claim| claim.node_token.clone());
            async move {
                let bearer = headers
                    .get(axum::http::header::AUTHORIZATION)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string);
                if latest.is_some_and(|token| bearer == Some(format!("Bearer {token}"))) {
                    Ok(axum::Json(
                        aura_exec_merge_queue::runner::RunnerPage::default(),
                    ))
                } else {
                    Err(axum::http::StatusCode::UNAUTHORIZED)
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

/// The app's runner link holds a client made at the runner's start; the
/// fleet's renewal, and any re-claim, leave it calling the node.
#[tokio::test]
async fn a_client_from_the_first_claim_keeps_calling_the_node_after_renewals() {
    use aura_exec_merge_queue::runner::RunnerApi;
    let (fleet, _, claims, machine) = fleet_claiming("aura-mq-p1").await;
    let (_, token) = fleet
        .claim_machine(&machine, None, NodeRole::Runner)
        .await
        .expect("claimed");
    let base = node_taking(Arc::clone(&claims)).await;
    let link = crate::hub::node_client::NodeClient::renewable(&machine.name, base, token);
    let released = RunnerApi::release(&link).await;
    assert!(released.is_ok(), "{released:?}");

    age_claims(&fleet, RECLAIM_AFTER);
    assert_eq!(fleet.renew_machine_claims().await.len(), 1);
    fleet
        .claim_machine(&machine, None, NodeRole::Runner)
        .await
        .expect("claimed again, as a start that finds it running does");
    assert_eq!(claims.lock().len(), 3);
    let released = RunnerApi::release(&link).await;
    assert!(released.is_ok(), "still linked: {released:?}");
}
