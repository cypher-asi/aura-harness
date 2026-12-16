//! HTTP admission is tested independently of local Git transport. Fixtures pin
//! their bare destination on the server side; production cannot grant a path.
use super::super::work_recovery::operate;
use super::support::{call, cloud_state_in, node_claim, NODE_TOKEN};
use aura_core_protocol::cloud::NodeRole;
use aura_core_types::AgentId;
use aura_engine_cloud::work_recovery::{WorkReply, WorkRequest, WORK_PATH};
use aura_exec_tools::git_tool::checkpoint::{Report, RestoreState};
use axum::http::StatusCode;
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::{tempdir, TempDir};

fn git(root: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}
struct Fixture {
    _tmp: TempDir,
    ws: PathBuf,
    remote: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        let ws = root.join("ws");
        let remote = root.join("origin.git");
        git(root, &["init", "--bare", "-b", "main", "origin.git"]);
        git(root, &["clone", remote.to_str().unwrap(), "ws"]);
        git(&ws, &["config", "user.name", "test"]);
        git(&ws, &["config", "user.email", "test@example.invalid"]);
        fs::write(ws.join("tracked"), "base").unwrap();
        git(&ws, &["add", "tracked"]);
        git(&ws, &["commit", "-m", "base"]);
        git(&ws, &["push", "origin", "main"]);
        Self {
            _tmp: tmp,
            ws,
            remote,
        }
    }
}

#[tokio::test]
async fn checkpoint_writes_the_expected_ref_parent_and_tree() {
    let f = Fixture::new();
    let base = git(&f.ws, &["rev-parse", "HEAD"]);
    fs::write(f.ws.join("tracked"), "edited").unwrap();
    fs::write(f.ws.join("new.txt"), "untracked").unwrap();
    let save = || WorkRequest::Checkpoint {
        member: "abcd".into(),
        max_mb: 1,
    };
    git(
        &f.ws,
        &["config", "remote.origin.pushurl", "/not-the-fixture"],
    );
    assert_eq!(
        operate(&f.ws, save(), f.remote.to_str())
            .await
            .unwrap_err()
            .0,
        StatusCode::PRECONDITION_FAILED
    );
    git(&f.ws, &["config", "--unset", "remote.origin.pushurl"]);
    let reply = operate(&f.ws, save(), f.remote.to_str()).await.unwrap();
    assert!(
        matches!(
            reply,
            WorkReply::Recovery {
                report: Report::Saved(_)
            }
        ),
        "{reply:?}"
    );
    let reference = "refs/aura/wip/abcd/main";
    assert_eq!(
        git(&f.remote, &["rev-parse", &format!("{reference}^1")]),
        base
    );
    assert_eq!(
        git(&f.remote, &["show", &format!("{reference}:tracked")]),
        "edited"
    );
    assert_eq!(
        git(&f.remote, &["show", &format!("{reference}:new.txt")]),
        "untracked"
    );
    assert_eq!(git(&f.remote, &["rev-parse", "main"]), base);
}

#[tokio::test]
async fn restore_reads_independently_authored_fixture_and_refuses_dirty_checkout() {
    let f = Fixture::new();
    let parent = f.ws.parent().unwrap();
    git(parent, &["clone", f.remote.to_str().unwrap(), "recipient"]);
    let dest = parent.join("recipient");
    fs::write(f.ws.join("tracked"), "known saved data").unwrap();
    git(
        &f.ws,
        &[
            "commit",
            "-am",
            "snapshot\n\nAura-Time: 42\nAura-Branch: main\nAura-Member: abcd",
        ],
    );
    git(&f.ws, &["push", "origin", "HEAD:refs/aura/wip/abcd/main"]);
    let restore = || async {
        let WorkReply::Recovery {
            report: Report::Restore(r),
        } = operate(
            &dest,
            WorkRequest::Restore {
                member: "abcd".into(),
            },
            f.remote.to_str(),
        )
        .await
        .unwrap()
        else {
            panic!("not a restore")
        };
        r.state
    };
    fs::write(dest.join("tracked"), "retain me").unwrap();
    assert_eq!(restore().await, RestoreState::RefusedDirty);
    assert_eq!(
        fs::read_to_string(dest.join("tracked")).unwrap(),
        "retain me"
    );
    git(&dest, &["restore", "tracked"]);
    assert_eq!(restore().await, RestoreState::Restored);
    assert_eq!(
        fs::read_to_string(dest.join("tracked")).unwrap(),
        "known saved data"
    );
}

#[tokio::test]
async fn only_claimed_hosted_member_can_inspect_and_no_claimed_git_means_no_recovery() {
    let f = Fixture::new();
    let data = tempdir().unwrap();
    let state = cloud_state_in(data.path(), Some(f.ws.clone()));
    let hex = "01".repeat(32);
    let inspect = json!({"member":hex,"operation":"inspect"});
    let send = |token, body| call(&state, "POST", WORK_PATH, token, Some(body));
    check_admission(&state, &hex).await;
    let injected = json!({"operation":"restore", "member":hex, "remote":"other"});
    assert!(send(Some(NODE_TOKEN), injected).await.0.is_client_error());
    let (status, clean) = send(Some(NODE_TOKEN), inspect.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        clean,
        json!({"result":"inspection","uncommitted":[],"unpushed":[]})
    );
    fs::write(f.ws.join("local"), "not saved").unwrap();
    let (_, dirty) = send(Some(NODE_TOKEN), inspect).await;
    assert_eq!(dirty["uncommitted"], json!(["?? local"]));
    for req in [
        json!({"member":hex,"operation":"checkpoint","max_mb":1}),
        json!({"member":hex,"operation":"restore"}),
    ] {
        assert_eq!(
            send(Some(NODE_TOKEN), req).await.0,
            StatusCode::PRECONDITION_FAILED
        );
    }
}

async fn check_admission(state: &crate::gateway::RouterState, hex: &str) {
    let inspect = json!({"member":hex,"operation":"inspect"});
    let send = |token, body| call(state, "POST", WORK_PATH, token, Some(body));
    let mut grant = node_claim();
    grant.node_id = "aura-vm-0123abcd4567ef890123456789abcdef".into();
    grant.owner = Some("0123abcd".into());
    grant.expires_in_secs = Some(600);
    grant.role = Some(NodeRole::Runner);
    state.cloud.apply_claim(grant.clone(), 8080);
    assert_eq!(
        send(Some(NODE_TOKEN), inspect.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    grant.role = Some(NodeRole::Agent);
    state.cloud.apply_claim(grant, 8080);
    assert_eq!(
        send(None, inspect.clone()).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(Some(NODE_TOKEN), inspect.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    state.cloud.host(AgentId::from_hex(hex).unwrap());
    assert_eq!(
        send(
            Some(NODE_TOKEN),
            json!({"operation":"inspect","member":"02".repeat(32)})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
}
