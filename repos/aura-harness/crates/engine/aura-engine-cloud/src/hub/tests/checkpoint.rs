//! Checkpoints of a cloud member taken and restored on its machine
//! ([`CloudHub::checkpoint_work`], [`CloudHub::restore_work`]).

use super::*;
use aura_exec_tools::git_tool::checkpoint::{FailKind, Report, Restore, RestoreState, Saved};
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(5);

/// A placed agent whose machine answers `aura node ...` with `stdout`,
/// and the commands it ran.
async fn placed_printing(
    stdout: String,
) -> (
    Arc<CloudHub>,
    tempfile::TempDir,
    AgentId,
    Arc<Mutex<Vec<String>>>,
) {
    let (hub, fake, dir) = hub();
    let ran = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&ran);
    fake.on_exec(Arc::new(move |_, command, _| {
        if command.contains("aura node") {
            seen.lock().push(command.to_string());
            crate::ExecOutput {
                exit_code: 0,
                stdout: stdout.as_bytes().to_vec(),
                stderr: Vec::new(),
            }
        } else {
            crate::ExecOutput::default()
        }
    }));
    let agent = AgentId::generate();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).expect("mkdir");
    adopt_machine_at(&hub, &fake, (agent, &project, None), "http://127.0.0.1:9").await;
    (hub, dir, agent, ran)
}

#[tokio::test]
async fn a_checkpoint_runs_in_the_workspace_and_reads_its_report() {
    let saved = Saved {
        sha: "a".repeat(40),
        branch: "aura/x-ab12".into(),
        ..Saved::default()
    };
    let line = format!("progress\n{}\n", Report::Saved(saved.clone()).line());
    let (hub, _dir, agent, ran) = placed_printing(line).await;

    let got = hub
        .checkpoint_work(agent, 100, true, LIMIT)
        .await
        .expect("saved");

    assert_eq!(got, saved);
    let command = ran.lock().first().cloned().unwrap_or_default();
    assert!(command.starts_with("cd \"/workspace\" && "), "{command}");
    assert!(
        command.contains(&format!("node checkpoint --member {}", agent.to_hex())),
        "{command}"
    );
}

#[tokio::test]
async fn a_machine_whose_aura_cant_checkpoint_is_unconfirmed() {
    let (hub, _dir, agent, _) =
        placed_printing("error: unrecognized subcommand 'checkpoint'\n".into()).await;
    let failed = hub
        .checkpoint_work(agent, 100, true, LIMIT)
        .await
        .expect_err("unconfirmed");
    assert_eq!(failed.kind, FailKind::Other);
    assert!(
        failed.message.contains("can't checkpoint"),
        "{}",
        failed.message
    );
}

#[tokio::test]
async fn a_restore_reads_its_report_and_an_agent_not_placed_has_none() {
    let restore = Restore {
        sha: Some("b".repeat(40)),
        ..Restore::only(RestoreState::Restored, "restored")
    };
    let (hub, _dir, agent, ran) = placed_printing(Report::Restore(restore.clone()).line()).await;
    assert_eq!(hub.restore_work(agent, LIMIT).await, restore);
    assert!(
        ran.lock()[0].contains("node restore --member"),
        "{:?}",
        ran.lock()
    );

    let other = hub.restore_work(AgentId::generate(), LIMIT).await;
    assert_eq!(other.state, RestoreState::Failed);
    let failed = hub
        .checkpoint_work(AgentId::generate(), 100, true, LIMIT)
        .await;
    assert!(failed.is_err());
}

#[tokio::test]
async fn only_named_members_are_checkpointed_before_their_machine_sleeps() {
    let line = Report::Saved(Saved::default()).line();
    let (hub, _dir, agent, ran) = placed_printing(line).await;
    hub.checkpoint_before_sleep(agent).await;
    assert!(ran.lock().is_empty(), "not a member the app named");

    hub.set_checkpoint_members([agent].into_iter().collect());
    hub.checkpoint_before_sleep(agent).await;
    let reports = hub.take_sleep_checkpoints();
    assert_eq!(reports.len(), 1);
    assert!(reports[0].1.is_ok(), "{reports:?}");
    assert!(hub.take_sleep_checkpoints().is_empty(), "taken once");
}

// Subprocess stand-in for the installed CLI: the real checkpoint runs with
// the environment of the boxd exec, without changing this test runner's env.
#[cfg(unix)]
#[tokio::test]
async fn fixture_node() {
    use aura_exec_tools::git_tool::checkpoint::{checkpoint, CheckpointRequest};
    let Ok(member) = std::env::var("FIXTURE_MEMBER") else {
        return;
    };
    let result = checkpoint(Path::new("."), &CheckpointRequest::new(member)).await;
    println!(
        "{}",
        result.map_or_else(Report::Failed, Report::Saved).line()
    );
}

#[cfg(unix)]
#[tokio::test]
async fn checkpoint_retries_auth_once_with_the_placed_repos_placeholder() {
    let (hub, fake, dir) = hub();
    let root = dir.path();
    let workspace = root.join("workspace");
    let bare = root.join("remote.git");
    test_git(root, &["init", "--bare", "remote.git"]);
    test_git(root, &["init", "-b", "main", "workspace"]);
    let unpushed = test_commit(&workspace, "work", "not shipped");
    let repo = RepoRef::from_remote("https://github.com/acme/example.git").unwrap();
    test_git(&workspace, &["remote", "add", "origin", &repo.https_url()]);
    let agent = AgentId::generate();
    adopt_machine(&hub, &fake, agent, &workspace, None).await;
    let canonical = RepoRef::from_full_name("acme/renamed").unwrap();
    let tokens = Arc::new(crate::github::FakeRepoTokens::new("fixture"));
    tokens.install_id(&repo, 42, "fixture", now_ms() + 3_600_000);
    tokens.install_id(&canonical, 42, "fixture", now_ms() + 3_600_000);
    hub.set_repo_tokens(Some(tokens));
    hub.repo_sync().ensure(&repo).await.expect("pin original");
    let secret = hub.repo_sync().secret_name(&repo);
    hub.placements
        .lock()
        .agents
        .get_mut(&agent.to_hex())
        .unwrap()
        .repo = Some(repo.clone());

    install_local_transport(root);
    let ran = Arc::new(Mutex::new(Vec::new()));
    fake.on_exec(checkpoint_runner(root.to_owned(), agent, secret, ran.clone()));
    hub.refresh_project_repository(&repo, &canonical).await.expect("deliver rename");
    assert_eq!(test_git(&workspace, &["remote", "get-url", "origin"]), canonical.https_url());
    ran.lock().clear();
    let saved = hub.checkpoint_work(agent, 100, false, LIMIT).await.expect("authenticated retry");
    assert_eq!(test_git(&workspace, &["rev-parse", "HEAD"]), unpushed);
    assert_eq!(test_git(&bare, &["rev-parse", &format!("{}^1", saved.sha)]), unpushed);
    assert_eq!(ran.lock().len(), 2);
    assert_eq!(test_git(&bare, &["rev-parse", &format!("refs/aura/wip/{}/main", agent.to_hex())]), saved.sha);
    reject_mismatched_push(&hub, agent, &workspace).await;
    assert_eq!(ran.lock().len(), 3);
    assert_eq!(test_git(&bare, &["rev-parse", &saved.refname]), saved.sha);
}

#[cfg(unix)]
fn install_local_transport(root: &Path) {
    use std::os::unix::fs::PermissionsExt;
    // Git calls this transport for push and ls-remote.
    // credential stack, then serve only the disposable local bare repo.
    let transport = root.join("git-remote-https");
    std::fs::write(&transport, r#"#!/bin/sh
[ "$2" = https://github.com/acme/renamed.git ] || exit 1
# Neither attempt may run while the repository is unlocked or exclusively locked.
lock=$(git rev-parse --git-common-dir)/aura-repository.lock
flock -sn "$lock" true && ! flock -xn "$lock" true || exit 1
# A sibling repository must not receive the retry credential.
if printf 'url=https://github.com/acme/other.git\n\n' | git credential fill >/dev/null 2>&1; then exit 1; fi
cred=$(printf 'url=%s\n\n' "$2" | git credential fill) || { echo 'authentication failed' >&2; exit 1; }
printf '%s\n' "$cred" | grep -qx 'password=bxds_fixture' || { echo 'authentication failed' >&2; exit 1; }
exec git remote-ext "$1" "ext::%S $FIXTURE_BARE"
"#).unwrap();
    std::fs::set_permissions(&transport, std::fs::Permissions::from_mode(0o700)).unwrap();
    let hex = agent.to_hex();
    let binary = std::env::current_exe().unwrap();
    let runner = format!(
        "\"$FIXTURE_BINARY\" --exact {}::fixture_node --nocapture",
        module_path!().split_once("::").unwrap().1
    );
    let ran = Arc::new(Mutex::new(Vec::new()));
    let seen = ran.clone();
    let workspace_copy = workspace.clone();
    let sandbox = root.to_path_buf();
    let remote = bare.clone();
    fake.on_exec(Arc::new(move |_, command, _| {
        seen.lock().push(command.to_owned());
        let cmd = command
            .replace("cd \"/workspace\"", "cd \"$PWD\"")
            .replace("cd '/workspace'", "cd \"$PWD\"")
            .replace(
                &format!("/usr/local/bin/aura node checkpoint --member {hex} --max-mb 100"),
                &runner,
            );
        let out = std::process::Command::new("sh")
            .args(["-c", &cmd])
            .current_dir(&workspace_copy)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &sandbox)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_EXEC_PATH", &sandbox)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("FIXTURE_BINARY", &binary)
            .env("FIXTURE_MEMBER", &hex)
            .env("FIXTURE_BARE", &remote)
            .env(&secret, "bxds_fixture")
            .env("AURA_GH_OTHER_DEADBEEF", "bxds_wrong")
            .output()
            .unwrap();
        crate::ExecOutput {
            exit_code: out.status.code().unwrap_or(-1),
            stdout: out.stdout,
            stderr: out.stderr,
        }
    }));
    hub.refresh_project_repository(&repo, &canonical)
        .await
        .expect("deliver rename");
    assert_eq!(
        test_git(&workspace, &["remote", "get-url", "origin"]),
        canonical.https_url()
    );
    ran.lock().clear();
    let saved = hub
        .checkpoint_work(agent, 100, false, LIMIT)
        .await
        .expect("authenticated retry");
    assert_eq!(test_git(&workspace, &["rev-parse", "HEAD"]), unpushed);
    assert_eq!(
        test_git(&bare, &["rev-parse", &format!("{}^1", saved.sha)]),
        unpushed
    );
    assert_eq!(ran.lock().len(), 2);
    assert_eq!(
        test_git(
            &bare,
            &[
                "rev-parse",
                &format!("refs/aura/wip/{}/main", agent.to_hex())
            ]
        ),
        saved.sha
    );
    std::fs::write(workspace.join("work"), "changed").unwrap();
    test_git(
        &workspace,
        &[
            "remote",
            "set-url",
            "--push",
            "origin",
            "https://github.com/acme/other.git",
        ],
    );
    let failed = hub
        .checkpoint_work(agent, 100, false, LIMIT)
        .await
        .unwrap_err();
    assert_eq!(
        failed.kind,
        FailKind::Other,
        "guard stops before invoking aura"
    );
    assert_eq!(ran.lock().len(), 3);
    assert_eq!(test_git(&bare, &["rev-parse", &saved.refname]), saved.sha);
}

/// A machine whose installed aura predates checkpoints (it answers as
/// clap does) and whose build beside it, once put there, saves; every
/// command it runs goes to `seen`.
fn old_node(seen: Arc<Mutex<Vec<String>>>, workspace: PathBuf) -> crate::fake::ExecHandler {
    use aura_exec_tools::git_tool::checkpoint::{checkpoint, CheckpointRequest};
    use std::sync::atomic::{AtomicBool, Ordering};
    let beside = Arc::new(AtomicBool::new(false));
    Arc::new(move |_, command, _| {
        seen.lock().push(command.to_string());
        let answer = |code: i32, out: &str, err: &str| crate::ExecOutput {
            exit_code: code,
            stdout: out.as_bytes().to_vec(),
            stderr: err.as_bytes().to_vec(),
        };
        if command.contains("/usr/local/bin/aura node") {
            return answer(2, "", "error: unrecognized subcommand 'checkpoint'\n");
        }
        if command.starts_with("test -x /var/tmp/aura-checkpoint-") {
            return answer(i32::from(!beside.load(Ordering::SeqCst)), "", "");
        }
        if command.contains("mv /tmp/aura.update /var/tmp/aura-checkpoint-") {
            beside.store(true, Ordering::SeqCst);
        }
        if command.contains("/var/tmp/aura-checkpoint-") && command.contains("node checkpoint") {
            assert!(beside.load(Ordering::SeqCst), "side build not installed");
            let (_, args) = command.split_once(" node checkpoint --member ").unwrap();
            let (member, max_mb) = args.split_once(" --max-mb ").unwrap();
            let request = CheckpointRequest {
                max_bytes: max_mb.parse::<u64>().unwrap().saturating_mul(1024 * 1024),
                backoff: Vec::new(),
                ..CheckpointRequest::new(member)
            };
            // FakeProvider's exec handler is synchronous; the node command is async.
            let result = tokio::task::block_in_place(|| {
                tokio::runtime::Handle::current().block_on(checkpoint(&workspace, &request))
            });
            let report = match result {
                Ok(saved) => Report::Saved(saved),
                Err(failed) => Report::Failed(failed),
            };
            return answer(0, &report.line(), "");
        }
        answer(0, "", "")
    })
}

/// A placed agent on a machine whose installed aura predates
/// checkpoints (it answers as clap does), on a hub with a cloud build
/// when `with_build`; the commands the machine ran.
async fn placed_on_an_old_node(
    with_build: bool,
) -> (
    Arc<CloudHub>,
    FakeProvider,
    tempfile::TempDir,
    AgentId,
    Arc<Mutex<Vec<String>>>,
) {
    let dir = tempfile::tempdir().expect("tempdir");
    let build = dir.path().join("aura-linux");
    std::fs::write(&build, b"the hub's aura build").expect("write");
    let store: Arc<dyn Store> =
        Arc::new(RocksStore::open(dir.path().join("db"), false).expect("open"));
    let fake = FakeProvider::new();
    let binary = if with_build {
        AuraBinary::Upload(build)
    } else {
        AuraBinary::Installed
    };
    let hub = CloudHub::new(
        CloudConfig::defaults(),
        store,
        dir.path().join("cloud"),
        Arc::new(fake.clone()),
        binary,
    )
    .expect("hub");
    let ran = Arc::new(Mutex::new(Vec::new()));
    fake.on_exec(old_node(Arc::clone(&ran), dir.path().join("workspace")));
    let agent = AgentId::generate();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).expect("mkdir");
    adopt_machine_at(&hub, &fake, (agent, &project, None), "http://127.0.0.1:9").await;
    ran.lock().clear();
    (hub, fake, dir, agent, ran)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_old_nodes_checkpoint_runs_with_the_hubs_build_beside_it_put_there_once() {
    let (hub, fake, dir, agent, ran) = placed_on_an_old_node(true).await;
    let root = dir.path();
    let origin = root.join("origin.git");
    let workspace = root.join("workspace");
    test_git(root, &["init", "--bare", "-b", "main", "origin.git"]);
    test_git(root, &["clone", "origin.git", "workspace"]);
    let shipped = test_commit(&workspace, "work.txt", "shipped");
    test_git(&workspace, &["push", "-u", "origin", "main"]);

    let recovery = format!("refs/aura/wip/{}/main", agent.to_hex());
    let mut head = shipped.clone();
    for (state, content) in ["shipped", "local commit", "dirty edit"]
        .into_iter()
        .enumerate()
    {
        if state == 1 {
            head = test_commit(&workspace, "work.txt", content);
        } else if state == 2 {
            std::fs::write(workspace.join("work.txt"), content).expect("dirty file");
        }
        let saved = hub
            .checkpoint_work(agent, 100, true, LIMIT)
            .await
            .expect("saved");
        assert_eq!(saved.refname, recovery);
        assert_eq!(saved.ahead.is_empty(), state == 0);
        assert_eq!(saved.dirty.is_empty(), state != 2);
        assert_eq!(test_git(&origin, &["rev-parse", &recovery]), saved.sha);
        assert_eq!(
            test_git(&origin, &["rev-parse", &format!("{recovery}^1")]),
            head
        );
        assert_eq!(
            test_git(&origin, &["show", &format!("{recovery}:work.txt")]),
            content
        );
        assert_eq!(
            test_git(&origin, &["rev-parse", "refs/heads/main"]),
            shipped
        );
    }

    assert_eq!(fake.calls_matching("Upload(").len(), 1, "put there once");
    assert_side_commands(&ran.lock());
}

fn assert_side_commands(ran: &[String]) {
    let side: Vec<&String> = ran
        .iter()
        .filter(|c| c.contains("/var/tmp/aura-checkpoint-") && c.contains("node checkpoint"))
        .collect();
    assert_eq!(side.len(), 3, "{ran:?}");
    assert!(side[0].starts_with("cd \"/workspace\" && "), "{}", side[0]);
    for untouched in ["/usr/local/bin/aura;", "install -m", "pkill", "systemctl"] {
        assert!(
            !ran.iter().any(|c| c.contains(untouched)),
            "the installed aura and its node are left alone: {ran:?}"
        );
    }
}

#[tokio::test]
async fn an_old_node_on_a_hub_without_a_cloud_build_is_unconfirmed_and_says_why() {
    let (hub, _fake, _dir, agent, _ran) = placed_on_an_old_node(false).await;
    let failed = hub
        .checkpoint_work(agent, 100, true, LIMIT)
        .await
        .expect_err("unconfirmed");
    assert_eq!(failed.kind, FailKind::Other);
    assert!(
        failed.message.contains("older than checkpoints")
            && failed.message.contains("no cloud build"),
        "{}",
        failed.message
    );
}
