use super::*;

/// Start a `slow` editing task of the harness's root claiming `paths`.
fn start(
    h: &Harness,
    paths: &[&str],
) -> tokio::task::JoinHandle<Result<aura_core_types::SubagentResult, String>> {
    let mut request = task_request(h.root, "slow");
    request.paths = paths.iter().map(ToString::to_string).collect();
    let hooks = h.hooks.clone();
    tokio::spawn(async move { hooks.dispatch(request).await })
}

/// The root's children, and how many of them are running a turn.
fn children(h: &Harness) -> (Vec<AgentInfo>, usize) {
    let children: Vec<AgentInfo> = h.host.tree(h.root).into_iter().skip(1).collect();
    let running = children
        .iter()
        .filter(|child| child.state == AgentState::Running)
        .count();
    (children, running)
}

async fn until(h: &Harness, done: impl Fn(&[AgentInfo], usize) -> bool) {
    for _ in 0..500 {
        let (children, running) = children(h);
        if done(&children, running) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never got there: {:?}", children(h));
}

#[tokio::test]
async fn editing_tasks_on_different_paths_run_side_by_side_and_on_shared_ones_one_at_a_time() {
    let h = harness(AgentHostConfig::default());
    let server = start(&h, &["crates/server/**"]);
    let docs = start(&h, &["docs/guide.md"]);
    until(&h, |_, running| running == 2).await;

    let main = start(&h, &["crates/server/src/main.rs"]);
    until(&h, |children, _| children.len() == 3).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(children(&h).1, 2, "it shares a file with the server task");

    for child in children(&h).0 {
        h.host
            .lifecycle(child.agent_id, LifecycleAction::Stop)
            .unwrap();
    }
    for run in [server, docs, main] {
        let result = run.await.unwrap().unwrap();
        assert_eq!(result.exit, SubagentExit::Cancelled, "{result:?}");
    }
    assert_eq!(
        h.host.tree(h.root).len(),
        1,
        "the waiting child is removed too"
    );
}

#[tokio::test]
async fn an_editing_task_without_paths_waits_for_the_one_editing() {
    let h = harness(AgentHostConfig::default());
    let first = start(&h, &[]);
    until(&h, |_, running| running == 1).await;
    let second = start(&h, &["docs/guide.md"]);
    until(&h, |children, _| children.len() == 2).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(children(&h).1, 1, "the first has the workspace to itself");

    for child in children(&h).0 {
        h.host
            .lifecycle(child.agent_id, LifecycleAction::Stop)
            .unwrap();
    }
    for run in [first, second] {
        assert_eq!(run.await.unwrap().unwrap().exit, SubagentExit::Cancelled);
    }
}
