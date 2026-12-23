//! A managed member's checkpoint is read off its machine and saved by
//! the hub ([`CloudHub::checkpoint_work`] on a managed fleet): from a
//! current node and from one before the bundle route, without the node's
//! own save, which no machine can carry out.

use super::ship_home::{bundled, file_part};
use super::*;
use crate::delta::{self, BRANCH_BUNDLE_PATH};
use crate::work_recovery::WORK_PATH;
use aura_exec_tools::git_tool::checkpoint::{restore, wip_ref, RestoreState, Saved};
use axum::extract::Query;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use std::collections::HashMap;
use std::time::Duration;

const PIN: &str = "aura/first-task-rus207";
const SECOND: &str = "aura/second-task-rus207";
const LIMIT: Duration = Duration::from_secs(60);

/// How the node of a test's machine is built.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Node {
    /// As machines launched today: it bundles branches
    Current,
    /// From before the bundle route: only its files and its patch
    BeforeTheRoute,
    /// Older still: its patch names no tree
    BeforeTheTree,
}

/// `git args` in `workspace` with `index` as its index, as a node runs
/// it; its output, including the final newline for Git patches.
fn git_with_index(workspace: &Path, index: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(workspace)
        .args(args)
        .env("GIT_INDEX_FILE", index)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git");
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// What a node's patch route answers for `workspace`: its working tree
/// written as a tree from a scratch index, `.env` files left out.
fn patch(workspace: &Path, build: Node) -> Response {
    let index = workspace.join(".git/aura-patch-test.index");
    std::fs::copy(workspace.join(".git/index"), &index).expect("copy the index");
    let exclude = [":(exclude,glob)**/.env", ":(exclude,glob)**/.env.*"];
    let add = [&["add", "-A", "--", "."][..], &exclude[..]].concat();
    git_with_index(workspace, &index, &add);
    let tree = git_with_index(workspace, &index, &["write-tree"]);
    let diff = git_with_index(workspace, &index, &["diff", "--cached", "--binary", "HEAD"]);
    let files = git_with_index(
        workspace,
        &index,
        &["diff", "--cached", "--name-only", "HEAD"],
    );
    std::fs::remove_file(&index).expect("remove the index");
    let tree = (build != Node::BeforeTheTree).then_some(tree.trim());
    let base = test_git(workspace, &["rev-parse", workspace::HUB_HEAD_REF]);
    axum::Json(serde_json::json!({
        "base_commit": base, "patch": diff,
        "files": files.lines().collect::<Vec<_>>(), "tree": tree,
    }))
    .into_response()
}

/// What a node's work route answers: an inspection is read from
/// `workspace`; a save or a restore is refused as every managed machine
/// refuses it, having no recovery broker.
fn work(workspace: &Path, operation: &str) -> Response {
    if operation != "inspect" {
        return StatusCode::PRECONDITION_FAILED.into_response();
    }
    let status = test_git(
        workspace,
        &["status", "--porcelain", "--untracked-files=all"],
    );
    let lines: Vec<&str> = status.lines().collect();
    axum::Json(serde_json::json!({
        "result": "inspection", "uncommitted": lines, "unpushed": [],
    }))
    .into_response()
}

/// A node at a local address over `workspace`, and the operations its
/// work route was asked for.
async fn node(workspace: PathBuf, build: Node) -> (String, Arc<Mutex<Vec<String>>>) {
    type Asked = Query<HashMap<String, String>>;
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (files, tree, inspected) = (workspace.clone(), workspace.clone(), workspace.clone());
    let inspected_for_recall = workspace.clone();
    let seen = Arc::clone(&asked);
    let mut app = axum::Router::new()
        .route("/health", get(|| async { "ok" }))
        .route(
            "/api/read-file-part",
            get(move |Query(query): Asked| {
                let files = files.clone();
                async move { file_part(&files, &query) }
            }),
        )
        .route(
            "/v1/workspace/patch",
            get(move || {
                let tree = tree.clone();
                async move { patch(&tree, build) }
            }),
        )
        .route(
            WORK_PATH,
            post(move |axum::Json(body): axum::Json<serde_json::Value>| {
                let operation = body["operation"].as_str().unwrap_or_default().to_string();
                seen.lock().push(operation.clone());
                let inspected = inspected.clone();
                async move { work(&inspected, &operation) }
            }),
        );
    if build == Node::Current {
        app = app.route(
            BRANCH_BUNDLE_PATH,
            get(move |Query(query): Asked| {
                let workspace = workspace.clone();
                async move { bundled(&workspace, query.get("branch").map_or("", String::as_str)) }
            }),
        );
    }
    let app = recall::routes(app, inspected_for_recall, Arc::clone(&asked));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move { axum::serve(listener, app).await });
    (base, asked)
}

/// A project with an `origin`, and its member on a managed machine
/// seeded from it: no remote there, the member's branch [`PIN`] at the
/// seeded commit.
struct Managed {
    hub: Arc<CloudHub>,
    fake: FakeProvider,
    dir: tempfile::TempDir,
    project: PathBuf,
    origin: PathBuf,
    machine: PathBuf,
    agent: AgentId,
    asked: Arc<Mutex<Vec<String>>>,
}

async fn managed(build: Node) -> Managed {
    managed_in(build, tempfile::tempdir().unwrap()).await
}

async fn managed_in(build: Node, dir: tempfile::TempDir) -> Managed {
    let (mut hub, fake, dir) = hub_in(dir);
    let origin = dir.path().join("origin.git");
    test_git(dir.path(), &["init", "-q", "--bare", "origin.git"]);
    let project = dir.path().join("project");
    project_repo(&project, Some(&origin.display().to_string()));
    test_git(&project, &["push", "-q", "origin", "main"]);
    let machine = dir.path().join("workspace");
    let (from, to) = (project.display().to_string(), machine.display().to_string());
    test_git(dir.path(), &["clone", "-q", &from, &to]);
    test_git(&machine, &["remote", "remove", "origin"]);
    test_git(&machine, &["update-ref", workspace::HUB_HEAD_REF, "HEAD"]);
    test_git(&machine, &["checkout", "-q", "-B", PIN]);
    let (base, asked) = node(machine.clone(), build).await;
    let agent = AgentId::new([1; 32]);
    let hex = agent.to_hex();
    let mut info = local_machine("aura-sc01-0101", &base);
    hub.placements
        .lock()
        .allocations
        .insert(hex.clone(), "a".repeat(64));
    info.labels
        .insert(names::LABEL_ROLE.into(), names::ROLE_AGENT.into());
    info.labels.insert(names::LABEL_AGENT.into(), hex.clone());
    info.labels.insert(
        names::LABEL_INSTALL.into(),
        hub.placements.lock().install.clone(),
    );
    info.labels.insert("aura.generation".into(), "a".repeat(64));
    adopt_machine_info(&hub, &fake, (agent, &project, Some(PIN)), info).await;
    answer_claims(&fake, false);
    hub.fleet.claim(&hex, &[]).await.expect("claimed");
    let fleet = crate::managed::runner_fixture(&dir, &base);
    Arc::get_mut(&mut hub).expect("one hub").managed = Some(Arc::new(fleet));
    Managed {
        hub,
        fake,
        dir,
        project,
        origin,
        machine,
        agent,
        asked,
    }
}

impl Managed {
    async fn checkpoint(&self, max_mb: u64) -> CheckpointResult {
        self.hub
            .checkpoint_work(self.agent, max_mb, false, LIMIT)
            .await
    }

    /// The member's checkpoint of `branch` on `origin`, when it has one.
    fn on_origin(&self, branch: &str) -> Option<String> {
        let refname = wip_ref(&self.agent.to_hex(), branch);
        let at = test_git(
            &self.origin,
            &["for-each-ref", "--format=%(objectname)", &refname],
        );
        Some(at).filter(|at| !at.is_empty())
    }

    /// A commit, an edit of a tracked file, new files in a new folder
    /// (one that does not compress, so it is read in more than one part)
    /// and a `.env` file on the machine; the commit.
    fn work_on_the_machine(&self) -> String {
        let head = test_commit(&self.machine, "m.txt", "the member's commit");
        std::fs::write(self.machine.join("a.txt"), "edited, not committed").expect("write");
        std::fs::create_dir(self.machine.join("notes")).expect("mkdir");
        std::fs::write(self.machine.join("notes/plan.md"), "next: finish").expect("write");
        let mut state = 0x2545_f491_u32;
        let noise: Vec<u8> = (0..200_000)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                state.to_be_bytes()[0]
            })
            .collect();
        std::fs::write(self.machine.join("notes/noise.bin"), noise).expect("write");
        std::fs::write(self.machine.join(".env"), "TOKEN=local").expect("write");
        head
    }

    /// Restore the member's newest checkpoint into a fresh clone of
    /// `origin` and check it holds the machine's work, file for file.
    async fn assert_restores(&self, saved: &Saved, head: &str) {
        let fresh = self.dir.path().join(format!("fresh-{}", saved.at_ms));
        let (from, to) = (
            self.origin.display().to_string(),
            fresh.display().to_string(),
        );
        test_git(self.dir.path(), &["clone", "-q", &from, &to]);
        let restored = restore(&fresh, &self.agent.to_hex()).await;
        assert_eq!(restored.state, RestoreState::Restored, "{restored:?}");
        assert_eq!(restored.sha.as_deref(), Some(saved.sha.as_str()));
        assert_eq!(test_git(&fresh, &["rev-parse", "HEAD"]), head);
        for file in ["m.txt", "a.txt", "notes/plan.md", "notes/noise.bin"] {
            assert_eq!(
                std::fs::read(fresh.join(file)).expect("restored"),
                std::fs::read(self.machine.join(file)).expect("on the machine"),
                "{file}"
            );
        }
        assert!(!fresh.join(".env").exists(), "never carried");
    }

    /// Nothing of the user's checkout moved, and the hub kept no ref of
    /// its own.
    fn assert_project_untouched(&self) {
        assert_eq!(test_git(&self.project, &["status", "--porcelain"]), "");
        assert_eq!(
            test_git(&self.project, &["rev-parse", "--abbrev-ref", "HEAD"]),
            "main"
        );
        assert_eq!(test_git(&self.project, &["branch", "--list", "aura/*"]), "");
        let carried = test_git(&self.project, &["for-each-ref", delta::CARRIED_REFS]);
        assert_eq!(carried, "", "gone once the checkpoint is confirmed");
    }
}

#[tokio::test]
async fn a_managed_members_work_is_saved_by_the_hub_and_restores_file_for_file() {
    let at = managed(Node::Current).await;
    let head = at.work_on_the_machine();
    assert!(!delta::has_commit(&at.project, &head));

    let saved = at.checkpoint(100).await.expect("saved");

    assert_eq!(saved.refname, wip_ref(&at.agent.to_hex(), PIN));
    assert_eq!(at.on_origin(PIN).as_deref(), Some(saved.sha.as_str()));
    assert_eq!((saved.branch.as_str(), saved.head.as_str()), (PIN, &*head));
    assert_eq!(saved.ahead.len(), 1, "{:?}", saved.ahead);
    assert_eq!(
        saved.dirty,
        ["M  a.txt", "A  notes/noise.bin", "A  notes/plan.md"]
    );
    assert_eq!(saved.skipped, [".env"], "what the tree never holds is said");
    // The node's own save, which no machine can carry out, is not asked.
    assert_eq!(*at.asked.lock(), ["inspect"]);
    at.assert_project_untouched();
    at.assert_restores(&saved, &head).await;

    let again = at.checkpoint(100).await.expect("saved");
    assert!(again.unchanged, "{again:?}");
    assert_eq!(again.sha, saved.sha);

    // A task branch made beside the pinned one is saved under its name.
    test_git(&at.machine, &["checkout", "-q", "-b", SECOND]);
    let next = test_commit(&at.machine, "n.txt", "the next task");
    let second = at.checkpoint(100).await.expect("saved");
    assert_eq!(
        (second.branch.as_str(), second.head.as_str()),
        (SECOND, &*next)
    );
    assert_eq!(at.on_origin(SECOND).as_deref(), Some(second.sha.as_str()));
    assert_eq!(at.on_origin(PIN).as_deref(), Some(saved.sha.as_str()));
    at.assert_project_untouched();
}

#[tokio::test]
async fn a_node_from_before_the_bundle_route_is_saved_from_its_object_files() {
    let at = managed(Node::BeforeTheRoute).await;
    let head = at.work_on_the_machine();

    let saved = at.checkpoint(100).await.expect("saved");
    assert_eq!(at.on_origin(PIN).as_deref(), Some(saved.sha.as_str()));
    at.assert_project_untouched();
    at.assert_restores(&saved, &head).await;

    // New work is read on top of what the project took, and chained.
    std::fs::remove_file(at.machine.join(".env")).expect("remove");
    let next = test_commit(&at.machine, "m.txt", "a second commit");
    let second = at.checkpoint(100).await.expect("saved");
    assert_eq!(second.head, next);
    let before = format!("{}^2", second.sha);
    assert_eq!(test_git(&at.origin, &["rev-parse", &before]), saved.sha);
    at.assert_restores(&second, &next).await;
}

#[tokio::test]
async fn a_file_past_the_size_limit_stays_on_the_machine_and_is_said() {
    let at = managed(Node::Current).await;
    let head = at.work_on_the_machine();
    std::fs::remove_file(at.machine.join(".env")).expect("remove");
    let large = "x".repeat(2 * 1024 * 1024);
    std::fs::write(at.machine.join("render.bin"), large).expect("write");

    let saved = at.checkpoint(1).await.expect("saved without it");

    assert_eq!(saved.skipped, ["render.bin"]);
    let files = test_git(&at.origin, &["ls-tree", "-r", "--name-only", &saved.sha]);
    assert_eq!(files, "a.txt\nm.txt\nnotes/noise.bin\nnotes/plan.md");
    at.assert_restores(&saved, &head).await;
}

#[tokio::test]
async fn work_that_cannot_be_read_is_not_saved_and_never_reads_as_none() {
    // Git packed the objects of a machine whose node can't bundle them.
    let packed = managed(Node::BeforeTheRoute).await;
    packed.work_on_the_machine();
    test_git(&packed.machine, &["gc", "-q", "--prune=now"]);
    // A node from before its patch named the working tree.
    let treeless = managed(Node::BeforeTheTree).await;
    treeless.work_on_the_machine();

    for (at, why) in [
        (&packed, "packed its objects"),
        (&treeless, "named its tree"),
    ] {
        let failed = at.checkpoint(100).await.expect_err("not saved");
        assert!(failed.message.contains(why), "{}", failed.message);
        assert_eq!(failed.branch, None, "nothing was read, not nothing found");
        assert!(!failed.has_work());
        assert_eq!(at.on_origin(PIN), None, "nothing was pushed");
        assert_eq!(test_git(&at.project, &["status", "--porcelain"]), "");
    }
}

#[tokio::test]
async fn a_push_origin_refuses_fails_with_the_work_listed_and_kept_here() {
    let at = managed(Node::Current).await;
    let head = at.work_on_the_machine();
    let refuse = "echo 'fatal: Authentication failed' >&2; false";
    test_git(
        &at.project,
        &["config", "remote.origin.receivepack", refuse],
    );

    let failed = at.checkpoint(100).await.expect_err("refused");

    assert_eq!(failed.kind.as_str(), "auth", "{failed:?}");
    assert_eq!(failed.head.as_deref(), Some(head.as_str()));
    assert_eq!((failed.ahead.len(), failed.dirty.len()), (1, 3));
    assert_eq!(at.on_origin(PIN), None);
    // The work is on this computer all the same, under the hub's ref.
    let kept = format!("{}/{}", delta::CARRIED_REFS, at.agent.to_hex());
    let parent = format!("{kept}^");
    assert_eq!(test_git(&at.project, &["rev-parse", &parent]), head);
}

#[tokio::test]
async fn a_machine_that_cannot_restore_is_told_what_its_checkpoint_is_to_it() {
    let at = managed(Node::Current).await;
    let none = at.hub.restore_work(at.agent, LIMIT).await;
    assert_eq!(none.state, RestoreState::NoCheckpoint, "{none:?}");

    at.work_on_the_machine();
    let saved = at.checkpoint(100).await.expect("saved");
    let same = at.hub.restore_work(at.agent, LIMIT).await;
    assert_eq!(same.state, RestoreState::AlreadyThere, "{same:?}");
    assert_eq!(same.sha.as_deref(), Some(saved.sha.as_str()));

    // The member went on working there: its machine is left alone.
    std::fs::write(at.machine.join("notes/plan.md"), "next: ship").expect("write");
    let dirty = at.hub.restore_work(at.agent, LIMIT).await;
    assert_eq!(dirty.state, RestoreState::RefusedDirty, "{dirty:?}");
    test_commit(&at.machine, "m.txt", "one more commit");
    let ahead = at.hub.restore_work(at.agent, LIMIT).await;
    assert_eq!(ahead.state, RestoreState::WorkspaceNewer, "{ahead:?}");

    // A new machine, seeded afresh: the checkpoint is work it lacks, and
    // the report names it for the member's next turn.
    let seeded = workspace::HUB_HEAD_REF;
    test_git(&at.machine, &["checkout", "-q", "-f", "-B", PIN, seeded]);
    test_git(&at.machine, &["clean", "-q", "-fd"]);
    let lacking = at.hub.restore_work(at.agent, LIMIT).await;
    assert_eq!(lacking.state, RestoreState::Failed, "{lacking:?}");
    assert_eq!(lacking.sha.as_deref(), Some(saved.sha.as_str()));
    assert_eq!(lacking.at_ms, Some(saved.at_ms));
    assert_eq!(lacking.branch.as_deref(), Some(PIN));
    assert!(lacking.message.contains(&saved.sha), "{}", lacking.message);
    at.assert_project_untouched();
}

mod archive_restart;
mod recall;
