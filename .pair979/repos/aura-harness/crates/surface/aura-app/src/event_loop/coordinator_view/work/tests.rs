//! `checkpoint_now`, `unsaved_work` and `recover_work` as a coordinator
//! calls them, against a real `git` and a bare origin.

use super::*;
use crate::event_loop::channels::{add_agent, create_channel};
use crate::event_loop::subagents::tests::fixture;
use crate::event_loop::tests::support::open_project;
use aura_exec_tools::{Sandbox, ToolConfig};
use aura_store_db::NewChannel;
use std::path::Path;

fn has_git() -> bool {
    crate::test_git::command()
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = crate::test_git::command()
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A project repo under `root` whose `main` is on a bare origin.
fn project_with_origin(root: &Path) -> (PathBuf, PathBuf) {
    let origin = root.join("origin.git");
    let repo = root.join("site");
    std::fs::create_dir_all(&repo).unwrap();
    let bare = origin.to_str().unwrap();
    git(root, &["init", "-q", "--bare", "-b", "main", bare]);
    git(&repo, &["init", "-q", "-b", "main"]);
    for (key, value) in [("user.name", "t"), ("user.email", "t@t")] {
        git(&repo, &["config", key, value]);
    }
    std::fs::write(repo.join("index.md"), "# Site\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "first"]);
    git(&repo, &["remote", "add", "origin", bare]);
    git(&repo, &["push", "-q", "origin", "main"]);
    (repo, origin)
}

fn channel(slug: &str, project_id: Option<String>) -> NewChannel {
    NewChannel {
        slug: slug.to_string(),
        title: slug.to_string(),
        project_id,
        ..NewChannel::default()
    }
}

/// What `kind` answers `caller` for `args`: whether it succeeded, and
/// its answer (JSON when it parses).
async fn call(
    hub: &Arc<AgentHub>,
    kind: WorkKind,
    caller: AgentId,
    args: Value,
) -> (bool, Value, String) {
    let link = HubLink::default();
    link.set(hub);
    let tool = WorkTool::new(link, kind);
    let sandbox = tempfile::tempdir().unwrap();
    let mut ctx = ToolContext::new(Sandbox::new(sandbox.path()).unwrap(), ToolConfig::default());
    ctx.caller_agent_id = Some(caller);
    let result = tool.execute(&ctx, args).await.unwrap();
    let stdout = String::from_utf8_lossy(&result.stdout).to_string();
    let said = format!("{stdout}{}", String::from_utf8_lossy(&result.stderr));
    let parsed = serde_json::from_str(&stdout).unwrap_or(Value::Null);
    (result.ok, parsed, said)
}

#[tokio::test]
async fn only_a_coordinator_uses_them_and_a_member_without_a_worktree_has_nothing_saved() {
    let fixture = fixture("unused");
    let site = create_channel(&fixture.hub, channel("site", None))
        .await
        .unwrap();
    let member = add_agent(&fixture.hub, site.coordinator, "reviewer")
        .unwrap()
        .agent_id();
    let hub = &fixture.hub;
    let named = json!({"member": member.to_hex()});

    for kind in WorkKind::ALL {
        let (ok, _, said) = call(hub, kind, member, named.clone()).await;
        assert!(
            !ok && said.contains("only a channel's coordinator"),
            "{said}"
        );
    }
    let (ok, _, said) = call(hub, WorkKind::CheckpointNow, site.coordinator, named).await;
    assert!(!ok && said.contains("isn't checkpointed"), "{said}");
    let (ok, listed, said) = call(hub, WorkKind::UnsavedWork, site.coordinator, json!({})).await;
    assert!(ok, "{said}");
    assert_eq!(listed["unsaved"], json!([]), "no worktree, nothing to list");
}

/// The names `unsaved_work` lists for `coordinator`.
async fn unsaved_names(hub: &Arc<AgentHub>, coordinator: AgentId) -> Vec<String> {
    let (ok, listed, said) = call(hub, WorkKind::UnsavedWork, coordinator, json!({})).await;
    assert!(ok, "{said}");
    listed["unsaved"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["member"].as_str().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn a_member_is_unsaved_until_checkpoint_now_and_recover_work_moves_its_checkpoint() {
    if !has_git() {
        return;
    }
    let fixture = fixture("unused");
    let root = tempfile::tempdir().unwrap();
    let (repo, origin) = project_with_origin(root.path());
    let (project_id, _) = open_project(&fixture.hub, &repo);
    let site = create_channel(&fixture.hub, channel("site", Some(project_id)))
        .await
        .unwrap();
    let hub = &fixture.hub;
    let coordinator = site.coordinator;
    let member = add_agent(hub, coordinator, "reviewer").unwrap().agent_id();
    let other = add_agent(hub, coordinator, "reviewer").unwrap().agent_id();
    let folder = lock(&hub.registry).project_folder(member).unwrap();
    std::fs::write(folder.join("draft.md"), "half done\n").unwrap();

    let (ok, listed, said) = call(hub, WorkKind::UnsavedWork, coordinator, json!({})).await;
    assert!(ok, "{said}");
    assert_eq!(
        listed["unsaved"][0]["work"],
        json!({"checked": false}),
        "{said}"
    );

    let (ok, saved, said) = call(
        hub,
        WorkKind::CheckpointNow,
        coordinator,
        json!({"member": member.to_hex()}),
    )
    .await;
    assert!(ok, "{said}");
    assert_eq!(saved["saved"], true);
    assert_eq!(saved["changed_files"], 1, "{said}");
    let sha = saved["checkpoint"].as_str().unwrap().to_string();
    let refs = git(
        &origin,
        &["for-each-ref", "--format=%(objectname)", "refs/aura/wip/"],
    );
    assert!(refs.contains(&sha), "on origin: {refs}");

    let names = unsaved_names(hub, coordinator).await;
    let name_of = |id: AgentId| lock(&hub.registry).find(id).unwrap().name.clone();
    assert!(!names.contains(&name_of(member)), "covered now: {names:?}");
    assert!(names.contains(&name_of(other)), "never checked: {names:?}");

    recovers_into_another_member(hub, coordinator, (member, other), &repo, &sha).await;
}

/// `recover_work` of `member` lists checkpoint `sha`, refuses an unknown
/// one, and makes `sha` picked by its prefix `other`'s newest.
async fn recovers_into_another_member(
    hub: &Arc<AgentHub>,
    coordinator: AgentId,
    (member, other): (AgentId, AgentId),
    repo: &Path,
    sha: &str,
) {
    let recover = |args: Value| call(hub, WorkKind::RecoverWork, coordinator, args);
    let (ok, listing, said) = recover(json!({"member": member.to_hex()})).await;
    assert!(ok, "{said}");
    assert_eq!(listing["checkpoints"][0]["sha"], sha, "{said}");
    assert_eq!(listing["checkpoints"][0]["uncommitted_files"], 1, "{said}");
    assert_eq!(listing["kept_machines"], json!([]), "no cloud: {said}");

    let (ok, _, said) = recover(json!({"member": member.to_hex(), "pick": "ffffffff"})).await;
    assert!(
        !ok && said.contains("no checkpoint or kept machine ffffffff"),
        "{said}"
    );

    let pick = json!({"member": member.to_hex(), "pick": &sha[..10], "into": other.to_hex()});
    let (ok, recovered, said) = recover(pick).await;
    assert!(ok, "{said}");
    assert_eq!(
        recovered["restore"], "restored before its next turn",
        "{said}"
    );
    let newest = list_checkpoints(repo, &other.to_hex()).await.unwrap();
    assert_eq!(
        newest.first().map(|l| l.sha.as_str()),
        recovered["recovered"].as_str(),
        "the pick is the other member's newest checkpoint"
    );
}

/// `member`'s machine of `install`, kept for recovery and hibernated.
fn kept_info(member: AgentId, install: &str) -> aura_engine_cloud::MachineInfo {
    use aura_engine_cloud::names::{
        LABEL_AGENT, LABEL_INSTALL, LABEL_KEPT_FROM, LABEL_KEPT_UNTIL, LABEL_ROLE, ROLE_KEPT,
    };
    use aura_engine_cloud::{MachineInfo, MachineStatus};
    let labels = [
        (LABEL_INSTALL, install),
        (LABEL_ROLE, ROLE_KEPT),
        (LABEL_AGENT, &member.to_hex()),
        (LABEL_KEPT_FROM, "aura-rev1-abcd"),
        (LABEL_KEPT_UNTIL, "4102444800"),
    ];
    MachineInfo {
        id: "m-kept".into(),
        name: "aura-rev1-abcd-kept-1".into(),
        status: MachineStatus::Hibernated,
        region: String::new(),
        vcpu: 2,
        memory_bytes: 0,
        disk_bytes: 0,
        domain: String::new(),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: false,
        shared: false,
        labels: labels
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect(),
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    }
}

/// A cloud hub on fake boxd holding `member`'s machine kept for
/// recovery, whose `aura node checkpoint` answers with `saved`.
fn kept_machine_of(
    member: AgentId,
    saved: &aura_exec_tools::git_tool::checkpoint::Saved,
    dir: &Path,
) -> (
    Arc<aura_engine_cloud::hub::CloudHub>,
    aura_engine_cloud::FakeProvider,
) {
    use aura_engine_cloud::{ExecOutput, FakeProvider};
    use aura_exec_tools::git_tool::checkpoint::Report;
    let store: Arc<dyn aura_store_db::Store> =
        Arc::new(aura_store_db::RocksStore::open(dir.join("db"), false).unwrap());
    let fake = FakeProvider::new();
    let cloud = aura_engine_cloud::hub::CloudHub::new(
        aura_config::CloudConfig::defaults(),
        store,
        dir.join("cloud"),
        Arc::new(fake.clone()),
        aura_engine_cloud::snapshots::AuraBinary::Installed,
    )
    .unwrap();
    let install = cloud.fleet().settings().install.clone();
    fake.insert_machine(kept_info(member, &install));
    let line = Report::Saved(saved.clone()).line();
    fake.on_exec(Arc::new(move |_, _, _| ExecOutput {
        exit_code: 0,
        stdout: line.as_bytes().to_vec(),
        stderr: Vec::new(),
    }));
    (cloud, fake)
}

#[tokio::test]
async fn recover_work_lists_a_kept_machine_and_saves_its_work_into_a_member() {
    if !has_git() {
        return;
    }
    let fixture = fixture("unused");
    let root = tempfile::tempdir().unwrap();
    let (repo, _origin) = project_with_origin(root.path());
    let (project_id, _) = open_project(&fixture.hub, &repo);
    let site = create_channel(&fixture.hub, channel("site", Some(project_id)))
        .await
        .unwrap();
    let hub = &fixture.hub;
    let member = add_agent(hub, site.coordinator, "reviewer")
        .unwrap()
        .agent_id();
    let saved = aura_exec_tools::git_tool::checkpoint::Saved {
        sha: "c".repeat(40),
        branch: "aura/rev1-task".into(),
        ..Default::default()
    };
    let (cloud, fake) = kept_machine_of(member, &saved, root.path());
    checkpoints::attach_cloud(hub, &cloud);
    let recover = |args: Value| call(hub, WorkKind::RecoverWork, site.coordinator, args);

    let (ok, listing, said) = recover(json!({"member": member.to_hex()})).await;
    assert!(ok, "{said}");
    let kept = &listing["kept_machines"][0];
    assert_eq!(kept["name"], "aura-rev1-abcd-kept-1", "{said}");
    assert_eq!(kept["was"], "aura-rev1-abcd");
    assert_eq!(kept["kept_until_ms"], 4_102_444_800_000_u64);

    let pick = json!({"member": member.to_hex(), "pick": "aura-rev1-abcd-kept-1"});
    let (ok, recovered, said) = recover(pick).await;
    assert!(ok, "{said}");
    assert_eq!(recovered["recovered"], saved.sha.as_str());
    let calls = fake.calls();
    assert!(
        calls.contains(&"Wake(aura-rev1-abcd-kept-1)".to_string()),
        "{calls:?}"
    );
    assert!(
        calls.contains(&"Hibernate(aura-rev1-abcd-kept-1)".to_string()),
        "{calls:?}"
    );
}
