use crate::fake::Call;
use crate::phases::tests::Fixture;
use crate::wire::{Code, LaunchState, Phase};

#[tokio::test]
async fn a_node_that_answers_is_not_started_again() {
    let f = Fixture::new();
    let id = f.start().await.unwrap().id;
    // The machine came up from a snapshot with its node already running.
    f.provider.state().boot_polls = 0;
    let view = f.advance(id).await.unwrap();
    assert_eq!(view.state, LaunchState::ReadyServer);
    let instance = f.launch(id).instance.unwrap();
    assert_eq!(f.provider.calls_of(Call::StartNode), vec![instance.clone()]);
    // A re-run of `node` (as after a lost reply) checks health and skips it.
    let again = Fixture::new();
    again.node.script().running.insert("fake:1".into());
    let (_, view) = again.launched().await;
    assert_eq!(view.state, LaunchState::ReadyServer);
    assert!(again.provider.calls_of(Call::StartNode).is_empty());
}

#[tokio::test]
async fn a_start_that_exits_shows_its_code_and_masked_log() {
    let f = Fixture::new();
    {
        let mut script = f.node.script();
        script.start_exit = 1;
        script.log = "booting\nAURA_NODE_TOKEN=s3cr3t\nerror: port 8080 in use\n".into();
    }
    let (id, view) = f.launched().await;
    assert_eq!(view.state, LaunchState::Failed);
    let failure = f.failure(id);
    assert_eq!(
        (failure.phase, &failure.code),
        (Phase::Node, &Code::NodeStartFailed)
    );
    assert!(
        failure.message.contains("exit code 1"),
        "{}",
        failure.message
    );
    assert!(
        failure.message.contains("error: port 8080 in use"),
        "{}",
        failure.message
    );
    assert!(!failure.message.contains("s3cr3t"), "{}", failure.message);
    assert_eq!(f.leftovers(), (0, 0));
}

#[tokio::test]
async fn a_binary_that_is_not_the_release_is_a_mismatch() {
    let f = Fixture::new();
    f.node.script().release_mismatch = true;
    let (id, _) = f.launched().await;
    let failure = f.failure(id);
    assert_eq!(failure.code, Code::ReleaseMismatch);
    assert!(failure.message.contains(crate::phases::tests::BUILD));
}
