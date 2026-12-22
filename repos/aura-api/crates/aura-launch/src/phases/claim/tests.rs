use crate::fake::{Call, FakeFault};
use crate::phases::tests::Fixture;
use crate::provider::NodeAnswer;
use crate::wire::{Code, LaunchState, Next, Phase};

#[tokio::test]
async fn a_valid_claim_is_recorded_with_the_clients_token() {
    let f = Fixture::new();
    let (id, view) = f.launched().await;
    assert_eq!(view.state, LaunchState::ReadyServer);
    let launch = f.launch(id);
    let claims = f.node.script().claims.clone();
    assert_eq!(
        claims,
        vec![(launch.machine.clone(), f.token.hash().to_hex())]
    );
    assert_eq!(launch.body.claimed.unwrap().protocol, 2);
}

/// A change to a good answer, and the field it breaks.
type Change = (fn(&mut NodeAnswer), &'static str);

#[tokio::test]
async fn each_field_that_differs_is_named() {
    let good = || NodeAnswer {
        node_id: crate::phases::tests::BASE.into(),
        build: crate::phases::tests::BUILD.into(),
        port: 8080,
        protocol: 2,
        sealed: 0,
        tools: Vec::new(),
        features: Vec::new(),
    };
    let table: [Change; 9] = [
        (|a| a.node_id = "other".into(), "node_id"),
        (|a| a.build = "0".repeat(16), "build"),
        (|a| a.port = 9090, "port"),
        (|a| a.protocol = 3, "protocol"),
        (|a| a.tools = vec!["secret value".into()], "tools"),
        (|a| a.features = vec!["secret value".into()], "features"),
        (|a| a.tools = vec!["git_ship".into(); 33], "tools"),
        (|a| a.features = vec!["turn_input".into(); 33], "features"),
        (|a| a.sealed = 1, "sealed"),
    ];
    for (change, field) in table {
        let f = Fixture::new();
        let mut answer = good();
        change(&mut answer);
        f.node.script().answer = Some(Some(answer));
        let (id, view) = f.launched().await;
        assert_eq!(view.state, LaunchState::Failed, "{field}");
        let failure = f.failure(id);
        assert_eq!(
            (failure.phase, &failure.code, failure.next),
            (Phase::Claim, &Code::ClaimRejected, Next::ContactSupport)
        );
        assert!(!failure.message.contains("secret value"));
        assert!(
            failure.message.contains(&format!("`{field}`")),
            "{}",
            failure.message
        );
        assert_eq!(f.leftovers(), (0, 0));
    }
}

#[tokio::test]
async fn a_claim_run_twice_answers_the_same() {
    let f = Fixture::new();
    f.provider.fail(Call::Claim, FakeFault::LostReply, 1);
    let (id, view) = f.launched().await;
    assert_eq!(view.state, LaunchState::ReadyServer);
    let claims = f.node.script().claims.clone();
    assert_eq!(claims.len(), 2);
    assert_eq!(claims[0], claims[1], "the same claim, so the node keeps it");
    assert!(f.launch(id).body.claimed.is_some());
}

#[tokio::test]
async fn a_node_that_never_answers_its_claim_is_unreachable() {
    let f = Fixture::new();
    f.provider.fail(Call::Claim, FakeFault::Timeout, 10);
    let (id, view) = f.launched().await;
    assert_eq!(view.state, LaunchState::Failed);
    let failure = f.failure(id);
    assert_eq!(
        (&failure.code, failure.next),
        (&Code::NodeUnreachable, Next::Retry)
    );
    assert_eq!(f.leftovers(), (0, 0));
}

#[tokio::test]
async fn the_nodes_tools_and_features_reach_the_client() {
    let f = Fixture::new();
    let (_, view) = f.launched().await;
    let node = view.machine.unwrap().node.unwrap();
    assert_eq!(
        node.tools,
        vec!["git_ship".to_owned(), "git_push".to_owned()]
    );
    assert_eq!(node.features, vec!["turn_input".to_owned()]);
}

#[tokio::test]
async fn a_claim_without_a_receipt_says_what_the_command_did_not_a_mismatch() {
    use crate::provider::NoReceipt;
    use crate::wire::Party;
    let table = [
        (
            NoReceipt::CommandFailed { exit_code: 1 },
            "exited with status 1 without a receipt, so the node did not take the claim",
        ),
        (NoReceipt::Empty, "succeeded but printed no receipt"),
        (NoReceipt::Oversized, "printed more than a receipt holds"),
        (
            NoReceipt::Undecodable,
            "printed something that is not a receipt",
        ),
    ];
    for (why, said) in table {
        let f = Fixture::new();
        {
            let mut script = f.node.script();
            script.answer = Some(None);
            script.no_receipt = why;
        }
        let (id, _) = f.launched().await;
        let failure = f.failure(id);
        assert_eq!(failure.code, Code::ClaimRejected, "{why:?}");
        assert_eq!(failure.party(), Party::Node, "{why:?}");
        assert!(failure.message.contains(said), "{}", failure.message);
        // Nothing was compared: no field of a receipt "differs".
        assert!(
            !failure.message.contains("other than"),
            "{}",
            failure.message
        );
    }
}
