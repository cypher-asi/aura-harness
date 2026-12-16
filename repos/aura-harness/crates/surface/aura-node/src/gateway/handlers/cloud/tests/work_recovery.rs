//! HTTP admission and real Git round trips over a disposable broker socket.
#![cfg(unix)]
mod fixture;
mod restart;
use super::super::work_recovery::operate;
use super::support::{call, cloud_state_in, node_claim, NODE_TOKEN};
use aura_core_protocol::cloud::NodeRole;
use aura_core_types::AgentId;
use aura_engine_cloud::work_recovery::{WorkReply, WorkRequest, WORK_PATH};
use aura_exec_tools::git_tool::checkpoint::{Report, RestoreState};
use axum::http::StatusCode;
use fixture::{invoke, Fault};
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

const MEMBER: &str = "0101010101010101010101010101010101010101010101010101010101010101";
const NODE: &str = "aura-vm-0123abcd4567ef890123456789abcdef";
const REFERENCE: &str =
    "refs/aura/wip/0101010101010101010101010101010101010101010101010101010101010101/main";
fn save() -> WorkRequest {
    WorkRequest::Checkpoint {
        member: MEMBER.into(),
        max_mb: 1,
    }
}
fn restore() -> WorkRequest {
    WorkRequest::Restore {
        member: MEMBER.into(),
    }
}

#[tokio::test]
async fn broker_round_trip_across_seeds_ignores_workspace_destinations() {
    let f = Fixture::new();
    let base = git(&f.ws, &["rev-parse", "HEAD"]);
    let parent = f.ws.parent().unwrap();
    git(parent, &["clone", f.remote.to_str().unwrap(), "recipient"]);
    let dest = parent.join("recipient");
    git(&dest, &["remote", "remove", "origin"]);
    git(
        &f.ws,
        &["config", "remote.origin.pushurl", "/not-the-fixture"],
    );
    git(
        &f.ws,
        &[
            "config",
            "url.file:///forbidden/.insteadOf",
            f.remote.to_str().unwrap(),
        ],
    );
    let config = fs::read(f.ws.join(".git/config")).unwrap();
    fs::write(f.ws.join("tracked"), "edited").unwrap();
    fs::write(f.ws.join("new.txt"), "untracked").unwrap();
    let Report::Saved(saved) = invoke(&f, &f.ws, save(), Fault::None).await.unwrap() else {
        panic!("missing receipt")
    };
    assert_eq!(fs::read(f.ws.join(".git/config")).unwrap(), config);
    assert_eq!(git(&f.remote, &["rev-parse", REFERENCE]), saved.sha);
    assert_eq!(
        git(&f.remote, &["rev-parse", &format!("{REFERENCE}^1")]),
        base
    );
    assert_eq!(
        git(&f.remote, &["show", &format!("{REFERENCE}:tracked")]),
        "edited"
    );
    assert_eq!(git(&f.remote, &["rev-parse", "main"]), base);
    assert_dirty_refusal(&f, &dest).await;
    let Report::Restore(restored) = invoke(&f, &dest, restore(), Fault::None).await.unwrap() else {
        panic!("missing restore")
    };
    assert_eq!(restored.state, RestoreState::Restored);
    assert_eq!(restored.sha, Some(saved.sha));
    assert_eq!(
        fs::read_to_string(dest.join("new.txt")).unwrap(),
        "untracked"
    );
    assert_eq!(fs::read_to_string(dest.join("tracked")).unwrap(), "edited");
    assert_eq!(git(&dest, &["remote"]), "");
}

#[tokio::test]
async fn repeated_saves_link_the_authoritative_previous_tip() {
    let f = Fixture::new();
    git(&f.ws, &["remote", "remove", "origin"]);
    let Report::Saved(first) = invoke(&f, &f.ws, save(), Fault::None).await.unwrap() else {
        panic!("not saved")
    };
    git(&f.ws, &["update-ref", REFERENCE, "HEAD"]);
    fs::write(f.ws.join("tracked"), "second").unwrap();
    let Report::Saved(second) = invoke(&f, &f.ws, save(), Fault::None).await.unwrap() else {
        panic!("not saved")
    };
    assert_ne!(first.sha, second.sha);
    assert_eq!(
        git(&f.remote, &["rev-parse", &format!("{REFERENCE}^2")]),
        first.sha
    );
    assert_eq!(
        git(&f.remote, &["show", &format!("{REFERENCE}:tracked")]),
        "second"
    );
}

#[tokio::test]
async fn partial_snapshot_and_workspace_programs_are_refused_before_broker_access() {
    let f = Fixture::new();
    let socket = f.ws.join("missing");
    fs::write(f.ws.join("large"), vec![0; 1024 * 1024 + 1]).unwrap();
    assert_eq!(
        operate(&f.ws, save(), "fixture", &socket)
            .await
            .unwrap_err()
            .0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    git(&f.ws, &["config", "filter.local.clean", "touch ran"]);
    fs::write(f.ws.join(".gitattributes"), "* filter=local").unwrap();
    assert_eq!(
        operate(&f.ws, save(), "fixture", &socket)
            .await
            .unwrap_err()
            .0,
        StatusCode::CONFLICT
    );
    assert!(!f.ws.join("ran").exists());
}

async fn assert_dirty_refusal(f: &Fixture, dest: &Path) {
    fs::write(dest.join("tracked"), "retain me").unwrap();
    let Report::Restore(r) = invoke(f, dest, restore(), Fault::None).await.unwrap() else {
        panic!("missing restore")
    };
    assert_eq!(r.state, RestoreState::RefusedDirty);
    assert_eq!(
        fs::read_to_string(dest.join("tracked")).unwrap(),
        "retain me"
    );
    git(dest, &["restore", "tracked"]);
}

#[tokio::test]
async fn no_stale_ref_or_unconfirmed_lease_can_authorize_recovery() {
    let f = Fixture::new();
    git(&f.ws, &["remote", "remove", "origin"]);
    git(&f.ws, &["update-ref", REFERENCE, "HEAD"]);
    for fault in [
        Fault::Expired,
        Fault::Long,
        Fault::MissingRepo,
        Fault::WrongMember,
        Fault::WrongNode,
        Fault::WrongOperation,
        Fault::WrongRef,
        Fault::WrongSha,
        Fault::NoReceipt,
        Fault::ChangedRepo,
    ] {
        assert_eq!(
            invoke(&f, &f.ws, save(), fault).await.unwrap_err(),
            StatusCode::PRECONDITION_FAILED
        );
    }
    assert_eq!(git(&f.remote, &["for-each-ref", "refs/aura/wip"]), "");
    let Report::Restore(r) = invoke(&f, &f.ws, restore(), Fault::None).await.unwrap() else {
        panic!("missing restore")
    };
    assert_eq!(r.state, RestoreState::NoCheckpoint);
}

#[tokio::test]
async fn independently_authored_restore_needs_matching_trailers_and_verified_pack() {
    let f = Fixture::new();
    let parent = git(&f.ws, &["rev-parse", "HEAD"]);
    fs::write(f.ws.join("tracked"), "independent").unwrap();
    let msg = format!(
        "snapshot\n\nAura-Time: 42\nAura-Branch: main\nAura-Member: {MEMBER}\nAura-Head: {parent}"
    );
    git(&f.ws, &["commit", "-am", &msg]);
    git(&f.ws, &["push", "origin", &format!("HEAD:{REFERENCE}")]);
    git(&f.ws, &["reset", "--hard", &parent]);
    for fault in [Fault::NoReceipt, Fault::ChangedRepo, Fault::WrongPack] {
        assert_eq!(
            invoke(&f, &f.ws, restore(), fault).await.unwrap_err(),
            StatusCode::PRECONDITION_FAILED
        );
        assert_eq!(fs::read_to_string(f.ws.join("tracked")).unwrap(), "base");
    }
    let Report::Restore(r) = invoke(&f, &f.ws, restore(), Fault::None).await.unwrap() else {
        panic!("missing restore")
    };
    assert_eq!(r.state, RestoreState::Restored);
    assert_eq!(
        fs::read_to_string(f.ws.join("tracked")).unwrap(),
        "independent"
    );
}

#[tokio::test]
async fn only_claimed_hosted_member_can_inspect_and_missing_broker_refuses_recovery() {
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

#[tokio::test]
async fn failed_inspection_never_reports_a_clean_checkout() {
    let f = Fixture::new();
    let data = tempdir().unwrap();
    let state = cloud_state_in(data.path(), Some(f.ws.clone()));
    let member = "01".repeat(32);
    check_admission(&state, &member).await;
    fs::write(f.ws.join(".git/index"), "broken index").unwrap();
    let request = json!({"member":member,"operation":"inspect"});
    let (status, reply) = call(&state, "POST", WORK_PATH, Some(NODE_TOKEN), Some(request)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(reply.get("uncommitted").is_none());
}

async fn check_admission(state: &crate::gateway::RouterState, hex: &str) {
    let inspect = json!({"member":hex,"operation":"inspect"});
    let send = |token, body| call(state, "POST", WORK_PATH, token, Some(body));
    let mut grant = node_claim();
    grant.node_id = NODE.into();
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
