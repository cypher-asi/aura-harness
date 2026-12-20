//! A branch shipped on a machine without `origin` reaches `origin`
//! through the hub ([`CloudHub::ship_home`]), and comes home on a pull
//! from a managed machine.

use super::reconnects::answer_claims;
use super::*;
use crate::delta::{self, BRANCH_BUNDLE_PATH, BRANCH_COUNT_HEADER, BRANCH_TIP_HEADER};
use crate::hub::CommitsOutcome;
use aura_exec_merge_queue::QueuedPush;
use axum::extract::Query;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use std::collections::HashMap;

const PIN: &str = "aura/first-task-rus207";
const SECOND: &str = "aura/second-task-rus207";
const OTHERS: &str = "aura/their-task-rus204";

/// What a node answers for `branch` of `workspace`: its commits past
/// what the hub seeded, bundled, as the node's route does.
pub(super) fn bundled(workspace: &Path, branch: &str) -> Response {
    let refname = format!("refs/heads/{branch}");
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .arg("-C")
            .arg(workspace)
            .args(args)
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let seeded = workspace::HUB_HEAD_REF;
    let Some(count) = git(&["rev-list", "--count", &refname, "--not", seeded]) else {
        return StatusCode::CONFLICT.into_response();
    };
    if count == "0" {
        return StatusCode::NO_CONTENT.into_response();
    }
    let file = workspace.join(".git/out.bundle");
    let path = file.display().to_string();
    git(&["bundle", "create", "-q", &path, &refname, "--not", seeded]).expect("bundle");
    let tip = git(&["rev-parse", &refname]).expect("tip");
    let bytes = std::fs::read(&file).expect("read");
    std::fs::remove_file(&file).expect("remove");
    (
        [(BRANCH_TIP_HEADER, tip), (BRANCH_COUNT_HEADER, count)],
        bytes,
    )
        .into_response()
}

/// A part of file `path` under `workspace`, as a node's
/// `/api/read-file-part` answers: the bytes and the file's whole size.
pub(super) fn file_part(workspace: &Path, query: &HashMap<String, String>) -> Response {
    let number = |key: &str| query.get(key).and_then(|n| n.parse::<usize>().ok());
    let path = query.get("path").map_or("", String::as_str);
    let Ok(bytes) = std::fs::read(workspace.join(path)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let from = number("offset").unwrap_or(0).min(bytes.len());
    let to = (from + number("len").unwrap_or(usize::MAX).min(bytes.len())).min(bytes.len());
    let size = bytes.len().to_string();
    ([("x-file-size", size)], bytes[from..to].to_vec()).into_response()
}

/// A node at a local address over `workspace`: a current one bundles its
/// branches, one from before that route serves only its files.
async fn node(workspace: PathBuf, build: Node) -> String {
    let mut app = axum::Router::new().route("/health", get(|| async { "ok" }));
    let files = workspace.clone();
    app = app.route(
        "/api/read-file-part",
        get(move |Query(query): Query<HashMap<String, String>>| {
            let files = files.clone();
            async move { file_part(&files, &query) }
        }),
    );
    if build == Node::Current {
        let serve = move |Query(query): Query<HashMap<String, String>>| {
            let workspace = workspace.clone();
            async move { bundled(&workspace, query.get("branch").map_or("", String::as_str)) }
        };
        app = app.route(BRANCH_BUNDLE_PATH, get(serve));
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

/// A project, its `origin` when it has one, and its agent on a machine
/// seeded from it the way a managed slot is: no remote, the agent's
/// branch [`PIN`] at the seeded commit.
struct Placed {
    hub: Arc<CloudHub>,
    dir: tempfile::TempDir,
    project: PathBuf,
    origin: PathBuf,
    machine: PathBuf,
    agent: AgentId,
    seed: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Node {
    Current,
    BeforeTheRoute,
}

async fn placed(with_origin: bool, node_build: Node) -> Placed {
    let (hub, fake, dir) = hub();
    let origin = dir.path().join("origin.git");
    test_git(dir.path(), &["init", "-q", "--bare", "origin.git"]);
    let project = dir.path().join("project");
    let url = origin.display().to_string();
    project_repo(&project, with_origin.then_some(url.as_str()));
    if with_origin {
        test_git(&project, &["push", "-q", "origin", "main"]);
    }
    let seed = test_git(&project, &["rev-parse", "HEAD"]);
    let machine = dir.path().join("workspace");
    let (from, to) = (project.display().to_string(), machine.display().to_string());
    test_git(dir.path(), &["clone", "-q", &from, &to]);
    test_git(&machine, &["remote", "remove", "origin"]);
    test_git(&machine, &["update-ref", workspace::HUB_HEAD_REF, "HEAD"]);
    test_git(&machine, &["checkout", "-q", "-B", PIN]);
    let base = node(machine.clone(), node_build).await;
    answer_claims(&fake, false);
    let agent = AgentId::new([1; 32]);
    adopt_machine_at(&hub, &fake, (agent, &project, Some(PIN)), &base).await;
    Placed {
        hub,
        dir,
        project,
        origin,
        machine,
        agent,
        seed,
    }
}

fn shipped(branch: &str, head: &str) -> QueuedPush {
    QueuedPush {
        branch: branch.to_string(),
        head: head.to_string(),
        remote: None,
    }
}

/// The tip of `branch` in the repo at `dir`, when it has the branch.
fn tip(dir: &Path, branch: &str) -> Option<String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "rev-parse",
            "-q",
            "--verify",
            &format!("refs/heads/{branch}"),
        ])
        .output()
        .expect("git");
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[tokio::test]
async fn a_branch_shipped_without_origin_is_published_and_queued_from_origin() {
    let at = placed(true, Node::Current).await;
    let head = test_commit(&at.machine, "m.txt", "the member's commit");
    assert!(
        !delta::has_commit(&at.project, &head),
        "the commit the queue called gone: only the machine has it"
    );

    let queued = at.hub.ship_home(at.agent, &shipped(PIN, &head)).await;
    let queued = queued.expect("shipped home");
    assert_eq!(queued.remote.as_deref(), Some("origin"));
    assert_eq!(
        (queued.branch.as_str(), queued.head.as_str()),
        (PIN, &*head)
    );
    assert_eq!(tip(&at.origin, PIN).as_deref(), Some(head.as_str()));
    assert!(delta::has_commit(&at.project, &head));
    assert_eq!(tip(&at.project, PIN), None, "no branch of the user's moved");
    assert_eq!(test_git(&at.project, &["status", "--porcelain"]), "");
    assert_eq!(
        test_git(&at.project, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "main"
    );

    // The turn's end reports the same push again: nothing changes.
    let again = at.hub.ship_home(at.agent, &shipped(PIN, &head)).await;
    assert_eq!(again.expect("again"), queued);

    // A task branch made beside the pinned one is the agent's too.
    test_git(&at.machine, &["checkout", "-q", "-b", SECOND]);
    let next = test_commit(&at.machine, "n.txt", "the next task");
    let queued = at.hub.ship_home(at.agent, &shipped(SECOND, &next)).await;
    assert_eq!(
        queued.expect("task branch").remote.as_deref(),
        Some("origin")
    );
    assert_eq!(tip(&at.origin, SECOND).as_deref(), Some(next.as_str()));
}

#[tokio::test]
async fn only_the_agents_own_branches_and_the_commits_on_them_are_published() {
    let at = placed(true, Node::Current).await;
    let head = test_commit(&at.machine, "m.txt", "the member's commit");
    test_git(&at.machine, &["checkout", "-q", "-b", OTHERS]);
    let theirs = test_commit(&at.machine, "o.txt", "under another agent's name");
    for (branch, commit) in [(OTHERS, theirs.as_str()), ("main", head.as_str())] {
        let refused = at.hub.ship_home(at.agent, &shipped(branch, commit)).await;
        let why = refused.expect_err("refused").to_string();
        assert!(why.contains("not a branch of this agent's"), "{why}");
    }
    assert_eq!(tip(&at.origin, OTHERS), None);
    assert_eq!(tip(&at.origin, "main").as_deref(), Some(at.seed.as_str()));

    // A commit only this computer has can't ride out under the branch.
    let local = test_commit(&at.project, "local.txt", "the user's unpushed commit");
    let refused = at.hub.ship_home(at.agent, &shipped(PIN, &local)).await;
    let why = refused.expect_err("refused").to_string();
    assert!(why.contains("does not hold the commit"), "{why}");
    assert_eq!(tip(&at.origin, PIN), None, "nothing was published");
}

#[tokio::test]
async fn a_machine_with_nothing_new_ships_only_what_origin_has() {
    let at = placed(true, Node::Current).await;
    let queued = at.hub.ship_home(at.agent, &shipped(PIN, &at.seed)).await;
    assert_eq!(queued.expect("the seed").remote.as_deref(), Some("origin"));
    assert_eq!(tip(&at.origin, PIN).as_deref(), Some(at.seed.as_str()));

    let local = test_commit(&at.project, "local.txt", "the user's unpushed commit");
    let refused = at.hub.ship_home(at.agent, &shipped(PIN, &local)).await;
    let why = refused.expect_err("refused").to_string();
    assert!(why.contains("nothing new"), "{why}");
    assert_eq!(tip(&at.origin, PIN).as_deref(), Some(at.seed.as_str()));
}

#[tokio::test]
async fn a_machine_whose_node_cannot_bundle_ships_from_its_object_files() {
    let at = placed(true, Node::BeforeTheRoute).await;
    std::fs::create_dir(at.machine.join("src")).expect("mkdir");
    let head = test_commit(&at.machine, "src/new.rs", "the member's commit");
    assert!(!delta::has_commit(&at.project, &head));

    let queued = at.hub.ship_home(at.agent, &shipped(PIN, &head)).await;
    assert_eq!(queued.expect("shipped").remote.as_deref(), Some("origin"));
    assert_eq!(tip(&at.origin, PIN).as_deref(), Some(head.as_str()));
    assert_eq!(
        test_git(&at.origin, &["show", &format!("{head}:src/new.rs")]),
        "the member's commit",
        "the same commit, file for file"
    );
    assert_eq!(test_git(&at.project, &["status", "--porcelain"]), "");
    assert_eq!(tip(&at.project, PIN), None, "no branch of the user's moved");

    // The next commit goes the same way, on top of the first.
    let next = test_commit(&at.machine, "src/new.rs", "a second commit");
    let again = at.hub.ship_home(at.agent, &shipped(PIN, &next)).await;
    assert_eq!(again.expect("shipped").remote.as_deref(), Some("origin"));
    assert_eq!(tip(&at.origin, PIN).as_deref(), Some(next.as_str()));

    // The same rules hold as for a bundle.
    let refused = at.hub.ship_home(at.agent, &shipped(OTHERS, &next)).await;
    assert!(refused.is_err());
    let local = test_commit(&at.project, "local.txt", "the user's unpushed commit");
    let refused = at.hub.ship_home(at.agent, &shipped(PIN, &local)).await;
    let why = refused.expect_err("refused").to_string();
    assert!(why.contains("nothing new"), "{why}");
    assert_eq!(tip(&at.origin, PIN).as_deref(), Some(next.as_str()));
}

/// The project can hold the machine's commit before the ship: under a
/// ref made by hand, never pushed. The read then has no object to fetch,
/// which is not a machine with nothing new.
#[tokio::test]
async fn a_commit_the_project_holds_under_another_ref_ships_from_object_files() {
    let at = placed(true, Node::BeforeTheRoute).await;
    let head = test_commit(&at.machine, "m.txt", "the member's commit");
    let from = at.machine.display().to_string();
    let spec = format!("refs/heads/{PIN}:refs/rus1030/original/first-task");
    test_git(&at.project, &["fetch", "-q", "--no-tags", &from, &spec]);
    assert!(delta::has_commit(&at.project, &head));
    assert!(!delta::on_origin(&at.project, &head));

    let queued = at.hub.ship_home(at.agent, &shipped(PIN, &head)).await;
    assert_eq!(queued.expect("shipped").remote.as_deref(), Some("origin"));
    assert_eq!(tip(&at.origin, PIN).as_deref(), Some(head.as_str()));
    assert_eq!(tip(&at.project, PIN), None, "no branch of the user's moved");

    // A commit the machine has no file for is still refused, with why.
    let local = test_commit(&at.project, "local.txt", "the user's unpushed commit");
    let refused = at.hub.ship_home(at.agent, &shipped(PIN, &local)).await;
    let why = refused.expect_err("refused").to_string();
    assert!(why.contains("nothing new"), "{why}");
    assert!(why.contains("could not be read from the machine"), "{why}");
    assert_eq!(tip(&at.origin, PIN).as_deref(), Some(head.as_str()));
}

#[tokio::test]
async fn a_machine_that_packed_its_objects_and_cannot_bundle_says_so() {
    let at = placed(true, Node::BeforeTheRoute).await;
    let head = test_commit(&at.machine, "m.txt", "the member's commit");
    test_git(&at.machine, &["gc", "-q", "--prune=now"]);
    let refused = at.hub.ship_home(at.agent, &shipped(PIN, &head)).await;
    let why = refused.expect_err("unreadable").to_string();
    assert!(why.contains("packed its objects"), "{why}");
    assert!(why.contains("new machine"), "{why}");
    assert_eq!(tip(&at.origin, PIN), None);
    assert!(!delta::has_commit(&at.project, &head));
}

#[tokio::test]
async fn a_project_without_origin_keeps_the_commits_for_a_local_landing() {
    let at = placed(false, Node::Current).await;
    let head = test_commit(&at.machine, "m.txt", "the member's commit");
    let queued = at.hub.ship_home(at.agent, &shipped(PIN, &head)).await;
    assert_eq!(queued.expect("kept"), shipped(PIN, &head));
    assert!(delta::has_commit(&at.project, &head));
    let kept = format!("{}/{PIN}", delta::SHIPPED_REFS);
    assert_eq!(test_git(&at.project, &["rev-parse", &kept]), head);
}

#[tokio::test]
async fn an_agent_that_is_not_placed_has_nothing_to_ship_home() {
    let (hub, _fake, _dir) = hub();
    let head = "0123456789abcdef0123456789abcdef01234567";
    let refused = hub
        .ship_home(AgentId::generate(), &shipped(PIN, head))
        .await;
    assert!(refused.expect_err("not placed").is_not_found());
}

#[tokio::test]
async fn a_pull_from_a_managed_machine_takes_the_pinned_branch_from_its_node() {
    let mut at = placed(false, Node::Current).await;
    let hex = at.agent.to_hex();
    let provider = crate::managed::runner_fixture(&at.dir, "http://127.0.0.1:9");
    Arc::get_mut(&mut at.hub).expect("one hub").managed = Some(Arc::new(provider));
    at.hub.fleet.ensure_awake(&hex).await.expect("claimed");
    let head = test_commit(&at.machine, "m.txt", "the member's commit");

    let placed = at.hub.placed_agent(at.agent).expect("placed");
    assert_eq!(
        at.hub.fetch_commits(&hex, &placed).await,
        CommitsOutcome::Fetched {
            branch: PIN.into(),
            commits: 1
        }
    );
    assert_eq!(tip(&at.project, PIN).as_deref(), Some(head.as_str()));
    let placed = at.hub.placed_agent(at.agent).expect("placed");
    assert_eq!(
        at.hub.fetch_commits(&hex, &placed).await,
        CommitsOutcome::None,
        "the same tip brings nothing new"
    );
}

/// The answer the hub sends down the agent's link.
async fn answered(
    rx: &mut mpsc::UnboundedReceiver<MeshFrame>,
) -> aura_core_protocol::cloud::IntegrationResult {
    match rx.recv().await {
        Some(MeshFrame::IntegrationResult(result)) => result,
        other => panic!("expected an answer, got {other:?}"),
    }
}

#[tokio::test]
async fn a_nodes_ship_call_is_answered_with_the_remote_or_with_why_not() {
    use aura_core_protocol::cloud::{IntegrationCall, SHIP_HOME_CALL};
    let at = placed(true, Node::Current).await;
    let head = test_commit(&at.machine, "m.txt", "the member's commit");
    let hex = at.agent.to_hex();
    let (frames, mut rx) = mpsc::unbounded_channel();
    let stop = CancellationToken::new();
    at.hub
        .links
        .lock()
        .insert(hex.clone(), Link { frames, stop });
    let ask = |call_id, branch: &str| IntegrationCall {
        call_id,
        agent: hex.clone(),
        tool: SHIP_HOME_CALL.into(),
        args: serde_json::json!({"branch": branch, "head": head}),
    };

    // No integrations are set: the hub's own call needs none.
    at.hub.take_integration_call(&hex, ask(1, PIN));
    let done = answered(&mut rx).await;
    assert_eq!(done.call_id, 1);
    assert_eq!(done.error, None);
    assert_eq!(done.result, Some(serde_json::json!({"remote": "origin"})));
    assert_eq!(tip(&at.origin, PIN).as_deref(), Some(head.as_str()));

    at.hub.take_integration_call(&hex, ask(2, OTHERS));
    let refused = answered(&mut rx).await;
    let why = refused.error.expect("refused");
    assert!(why.contains("not a branch of this agent's"), "{why}");
    assert_eq!(refused.result, None);
    assert_eq!(tip(&at.origin, OTHERS), None);

    // Another machine can't ask for this agent.
    let mut forged = ask(3, PIN);
    forged.agent = AgentId::new([9; 32]).to_hex();
    at.hub.take_integration_call(&hex, forged);
    let why = answered(&mut rx).await.error.expect("refused");
    assert!(why.contains("only for its own agent"), "{why}");
}
