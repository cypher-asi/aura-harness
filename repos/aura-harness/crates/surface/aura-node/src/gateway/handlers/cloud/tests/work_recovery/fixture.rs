//! Independent implementation of the host end, bound to one disposable repo.
use super::{
    git, json, operate, tempdir, Fixture, Path, Report, StatusCode, WorkReply, WorkRequest,
    REFERENCE,
};
use serde_json::Value;
use std::{
    io::Write,
    process::{Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Fault {
    None,
    Expired,
    Long,
    MissingRepo,
    WrongMember,
    WrongNode,
    WrongOperation,
    WrongRef,
    WrongSha,
    NoReceipt,
    ChangedRepo,
    WrongPack,
}

pub(super) async fn invoke(
    f: &Fixture,
    root: &Path,
    request: WorkRequest,
    fault: Fault,
) -> Result<Report, StatusCode> {
    let dir = tempdir().unwrap();
    let socket = dir.path().join("broker");
    let listener = UnixListener::bind(&socket).unwrap();
    let (reply, ()) = tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(
            operate(root, request, super::NODE, &socket),
            serve(&listener, &f.remote, fault)
        )
    })
    .await
    .unwrap();
    drop(dir);
    assert!(!socket.exists());
    let WorkReply::Recovery { report } = reply.map_err(|e| e.0)? else {
        panic!("not recovery")
    };
    Ok(report)
}

async fn write(socket: &mut UnixStream, data: &Value) {
    let bytes = serde_json::to_vec(data).unwrap();
    socket
        .write_u16(u16::try_from(bytes.len()).unwrap())
        .await
        .unwrap();
    socket.write_all(&bytes).await.unwrap();
}

pub(super) async fn serve(listener: &UnixListener, remote: &Path, fault: Fault) {
    let (mut socket, _) = listener.accept().await.unwrap();
    let len = socket.read_u16().await.unwrap();
    let mut bytes = vec![0; usize::from(len)];
    socket.read_exact(&mut bytes).await.unwrap();
    let mut scope: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(scope["node"], super::NODE);
    assert_eq!(scope["member"], super::MEMBER);
    let save = scope["operation"] == "checkpoint";
    if save {
        assert_eq!(scope["target"]["reference"], REFERENCE);
    } else {
        assert_eq!(scope["operation"], "restore");
        assert!(scope["target"].is_null());
        let sha = git(
            remote,
            &["for-each-ref", "--format=%(objectname)", REFERENCE],
        );
        if !sha.is_empty() {
            scope["target"] = json!({"reference":REFERENCE, "sha":sha});
        }
    }
    let mut lease = grant(&scope, remote, save);
    let reject = corrupt(&mut lease, fault);
    write(&mut socket, &lease).await;
    if reject {
        return;
    }
    let published = if save {
        Some(upload(remote, &mut socket, &lease, fault).await)
    } else {
        if !lease["scope"]["target"].is_null() {
            send_pack(remote, &mut socket, fault).await;
        }
        None
    };
    confirm(socket, lease, published, fault).await;
}

async fn upload(remote: &Path, socket: &mut UnixStream, lease: &Value, fault: Fault) -> String {
    if lease["previous"].is_string() {
        send_pack(remote, socket, fault).await;
    }
    let mut sha = [0; 40];
    socket.read_exact(&mut sha).await.unwrap();
    let sha = std::str::from_utf8(&sha).unwrap();

    let size = socket.read_u64().await.unwrap();
    assert!(size < 1024 * 1024);
    let mut pack = vec![0; usize::try_from(size).unwrap()];
    socket.read_exact(&mut pack).await.unwrap();
    if fault == Fault::None {
        publish(
            remote,
            &pack,
            sha,
            lease["previous"].as_str().unwrap_or_default(),
        );
    }
    sha.into()
}

async fn confirm(
    mut socket: UnixStream,
    mut lease: Value,
    published: Option<String>,
    fault: Fault,
) {
    if fault == Fault::NoReceipt {
        return;
    }
    if fault == Fault::ChangedRepo {
        lease["repository_id"] = json!(13);
    }
    write(
        &mut socket,
        &json!({"verified":lease, "published":published}),
    )
    .await;
}

fn grant(scope: &Value, remote: &Path, save: bool) -> Value {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let previous = git(
        remote,
        &["for-each-ref", "--format=%(objectname)", REFERENCE],
    );
    let previous = (save && !previous.is_empty()).then_some(previous);
    json!({"scope":scope,"repository_id":42,"expires_at":now+60,"previous":previous})
}

fn corrupt(lease: &mut Value, fault: Fault) -> bool {
    match fault {
        Fault::Expired => lease["expires_at"] = json!(0),
        Fault::Long => lease["expires_at"] = json!(u64::MAX),
        Fault::MissingRepo => lease["repository_id"] = json!(0),
        Fault::WrongMember => lease["scope"]["member"] = json!("1234"),
        Fault::WrongNode => lease["scope"]["node"] = json!("another"),
        Fault::WrongOperation => lease["scope"]["operation"] = json!("restore"),
        Fault::WrongRef => lease["scope"]["target"]["reference"] = json!("refs/heads/main"),
        Fault::WrongSha => lease["scope"]["target"]["sha"] = json!("a".repeat(40)),
        _ => return false,
    }
    true
}

fn publish(remote: &Path, pack: &[u8], sha: &str, previous: &str) {
    let mut child = Command::new("git")
        .current_dir(remote)
        .args(["index-pack", "--strict", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(pack).unwrap();
    assert!(child.wait().unwrap().success());
    git(remote, &["update-ref", REFERENCE, sha, previous]);
    assert_eq!(git(remote, &["rev-parse", REFERENCE]), sha);
}

async fn send_pack(remote: &Path, socket: &mut UnixStream, fault: Fault) {
    let mut child = Command::new("git")
        .current_dir(remote)
        .args(["pack-objects", "--stdout", "--revs"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let reference = if fault == Fault::WrongPack {
        "main"
    } else {
        REFERENCE
    };
    writeln!(child.stdin.take().unwrap(), "{reference}").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    socket.write_u64(out.stdout.len() as u64).await.unwrap();
    socket.write_all(&out.stdout).await.unwrap();
}
