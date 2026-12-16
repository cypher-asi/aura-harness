//! Real Unix peers and Git transport. The only replacements are the issuer and
//! a test-only filesystem destination; neither can be selected on the wire.
use super::*;
use authority::Binding;
use serde_json::{json, Value};
use std::cell::Cell;

struct Issuer {
    binding: Binding,
    remote: Stage,
    calls: Cell<usize>,
    change_at: usize,
    interrupt: Option<tokio::sync::Notify>,
    expired: bool,
}
impl Issuer {
    async fn new() -> Result<Self> {
        Ok(Self {
            binding: Binding {
                tenant: "org:user".into(),
                node: "vm".into(),
                generation: "a".repeat(64),
                members: ["b".repeat(64)],
                repository_id: 42,
                repository: "team/project".into(),
            },
            remote: Stage::new().await?,
            calls: Cell::new(0),
            change_at: 0,
            interrupt: None,
            expired: false,
        })
    }
    fn request(&self, sha: Option<&str>) -> Value {
        let target = sha
            .map(|sha| json!({"sha":sha,"reference":format!("{}aura/task",self.binding.prefix())}));
        json!({"node":"vm","member":self.binding.members[0],"operation":if sha.is_some(){"checkpoint"}else{"restore"},"target":target})
    }
}
impl Authority for Issuer {
    fn binding(&self) -> &Binding {
        &self.binding
    }
    async fn grant(&self, _: Operation) -> Result<Grant> {
        let mut binding = self.binding.clone();
        self.calls.set(self.calls.get() + 1);
        if self.calls.get() == 3 {
            if let Some(signal) = &self.interrupt {
                signal.notify_one();
                std::future::pending::<()>().await;
            }
        }
        if self.calls.get() == self.change_at {
            binding.repository_id += 1;
        }
        Ok(Grant {
            binding,
            expires_at: if self.expired { 0 } else { now()? + 110 },
            token: "fixture".into(),
            local: Some(self.remote.0.path().into()),
        })
    }
}
async fn connect() -> Result<(UnixStream, UnixStream, Peer)> {
    let (client, server) = UnixStream::pair()?;
    let cred = server.peer_cred()?;
    let pid = cred.pid().unwrap();
    Ok((
        client,
        server,
        Peer {
            uid: cred.uid(),
            pid,
            start: authority::start(pid).await?,
        },
    ))
}
async fn read(socket: &mut UnixStream) -> Result<Value> {
    let mut bytes = vec![0; usize::from(socket.read_u16().await?)];
    socket.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes)?)
}
async fn make(stage: &Stage, parents: &[&str], message: &str) -> Result<String> {
    let mut cmd = stage.command();
    for who in ["AUTHOR", "COMMITTER"] {
        cmd.env(format!("GIT_{who}_NAME"), "aura")
            .env(format!("GIT_{who}_EMAIL"), "aura@localhost");
    }
    let file = stage.0.path().join("data");
    tokio::fs::write(&file, "unpublished work\n").await?;
    let blob = stage.run(&["hash-object", "-w", "data"]).await?;
    stage
        .run(&[
            "update-index",
            "--add",
            "--cacheinfo",
            "100644",
            blob.trim(),
            "notes",
        ])
        .await?;
    let tree = stage.run(&["write-tree"]).await?;
    cmd.args(["commit-tree", tree.trim(), "-m", message]);
    for parent in parents {
        cmd.args(["-p", parent]);
    }
    Ok(output(&mut cmd).await?.trim().into())
}
async fn receive(stage: &Stage, socket: &mut UnixStream) -> Result<()> {
    let size = socket.read_u64().await?;
    ensure!((1..=PACK_LIMIT).contains(&size));
    let mut file = scratch().await?;
    ensure!(copy(&mut socket.take(size), &mut file).await? == size);
    file.rewind().await?;
    output(
        stage
            .command()
            .args(["index-pack", "--strict", "--stdin"])
            .stdin(file.into_std().await),
    )
    .await?;
    Ok(())
}
async fn save(issuer: &Issuer, source: &Stage, head: &str, time: u64) -> Result<String> {
    let member = &issuer.binding.members[0];
    let text=format!("aura checkpoint of aura/task\n\nAura-Member: {member}\nAura-Branch: aura/task\nAura-Head: {head}\nAura-Time: {time}\n");
    let original = make(source, &[head], &text).await?;
    let (mut client, server, peer) = connect().await?;
    let request = issuer.request(Some(&original));
    let send = async {
        write(&mut client, &request).await?;
        let lease = read(&mut client).await?;
        let sha = if let Some(old) = lease["previous"].as_str() {
            receive(source, &mut client).await?;
            make(source, &[head, old], &text).await?
        } else {
            original
        };
        client.write_all(sha.as_bytes()).await?;
        source.send(&mut client, &sha).await?;
        let receipt = read(&mut client).await?;
        assert_eq!(receipt, json!({"verified":lease,"published":sha}));
        Ok::<_, anyhow::Error>(sha)
    };
    let ((), sha) = tokio::try_join!(serve(server, &peer, issuer), send)?;
    Ok(sha)
}
#[tokio::test]
async fn receipt_repeat_and_restore_to_empty_repository() -> Result<()> {
    let issuer = Issuer::new().await?;
    let source = Stage::new().await?;
    let head = make(&source, &[], "base").await?;
    let first = save(&issuer, &source, &head, 100).await?;
    let second = save(&issuer, &source, &head, 200).await?;
    assert_ne!(first, second);
    let (mut client, server, peer) = connect().await?;
    let restore = async {
        write(&mut client, &issuer.request(None)).await?;
        let lease = read(&mut client).await?;
        assert_eq!(lease["scope"]["target"]["sha"], second);
        let dest = Stage::new().await?;
        receive(&dest, &mut client).await?;
        assert_eq!(
            read(&mut client).await?,
            json!({"verified":lease,"published":null})
        );
        assert_eq!(
            dest.run(&["rev-parse", &format!("{second}^2")])
                .await?
                .trim(),
            first
        );
        assert_eq!(
            dest.run(&["show", &format!("{second}:notes")]).await?,
            "unpublished work\n"
        );
        Ok::<_, anyhow::Error>(())
    };
    tokio::try_join!(serve(server, &peer, &issuer), restore)?;
    Ok(())
}
#[tokio::test]
async fn denies_invalid_peer_scope_and_expiry_before_lease() -> Result<()> {
    let mut issuer = Issuer::new().await?;
    for fault in [
        "pid",
        "uid",
        "start",
        "node",
        "member",
        "repo",
        "expired",
        "path",
        "namespace",
    ] {
        let (mut client, server, mut peer) = connect().await?;
        let mut request = issuer.request(Some(&"a".repeat(40)));
        issuer.expired = fault == "expired";
        issuer.binding.repository_id = 42;
        match fault {
            "pid" => peer.pid += 1,
            "uid" => peer.uid += 1,
            "start" => peer.start += 1,
            "node" | "member" => request[fault] = json!("someone-else"),
            "repo" => issuer.binding.repository_id = 0,
            "path" => request["path"] = json!("/tmp/other"),
            "namespace" => request["target"]["reference"] = json!("refs/heads/main"),
            _ => {}
        }
        write(&mut client, &request).await?;
        assert!(serve(server, &peer, &issuer).await.is_err(), "{fault}");
        assert!(read(&mut client).await.is_err());
    }
    Ok(())
}
#[tokio::test]
async fn changed_before_publish_prevents_write_after_publish_prevents_receipt() -> Result<()> {
    for change_at in [2, 3] {
        let issuer = Issuer {
            change_at,
            ..Issuer::new().await?
        };
        let source = Stage::new().await?;
        let head = make(&source, &[], "base").await?;
        assert!(save(&issuer, &source, &head, 100).await.is_err());
        assert_eq!(issuer.calls.get(), change_at);
        assert_eq!(
            issuer.remote.run(&["for-each-ref"]).await?.is_empty(),
            change_at == 2
        );
    }
    Ok(())
}
#[tokio::test]
async fn invalid_pack_never_publishes() -> Result<()> {
    let issuer = Issuer::new().await?;
    let (mut client, server, peer) = connect().await?;
    let sha = "a".repeat(40);
    write(&mut client, &issuer.request(Some(&sha))).await?;
    client.write_all(sha.as_bytes()).await?;
    client.write_u64(4).await?;
    client.write_all(b"junk").await?;
    assert!(serve(server, &peer, &issuer).await.is_err());
    assert_eq!(read(&mut client).await?["repository_id"], 42);
    assert!(read(&mut client).await.is_err());
    assert!(issuer.remote.run(&["for-each-ref"]).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn missing_independent_readback_never_confirms_a_successful_push() -> Result<()> {
    let issuer = Issuer::new().await?;
    // receive-pack accepts the write, but upload-pack hides it from ls-remote.
    issuer
        .remote
        .run(&["config", "uploadpack.hideRefs", "refs/aura/"])
        .await?;
    let source = Stage::new().await?;
    let head = make(&source, &[], "base").await?;
    assert!(save(&issuer, &source, &head, 100).await.is_err());
    assert_eq!(issuer.calls.get(), 2);
    assert!(!issuer.remote.run(&["for-each-ref"]).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn rejected_cas_does_not_replace_a_concurrent_tip() -> Result<()> {
    let issuer = Issuer::new().await?;
    let source = Stage::new().await?;
    let head = make(&source, &[], "base").await?;
    let first = save(&issuer, &source, &head, 100).await?;
    let next = make(&source, &[&first], "not a snapshot").await?;
    let grant = issuer.grant(Operation::Checkpoint).await?;
    let reference = format!("{}aura/task", issuer.binding.prefix());
    assert!(source
        .publish(&grant, &reference, &next, None)
        .await
        .is_err());
    assert_eq!(source.tip(&grant, &reference).await?, Some(first));
    Ok(())
}

#[tokio::test]
async fn interrupted_confirmation_leaves_one_ambiguous_publication_without_replay() -> Result<()> {
    let issuer = Issuer {
        interrupt: Some(tokio::sync::Notify::new()),
        ..Issuer::new().await?
    };
    let source = Stage::new().await?;
    let head = make(&source, &[], "base").await?;
    // Drop both ends after the push and readback, before confirmation.
    tokio::select! {
        result=save(&issuer,&source,&head,100)=> panic!("unexpected receipt: {result:?}"),
        ()=issuer.interrupt.as_ref().unwrap().notified()=>{}
    }
    assert_eq!(issuer.calls.get(), 3);
    let reference = format!("{}aura/task", issuer.binding.prefix());
    let tip = issuer.remote.run(&["rev-parse", &reference]).await?;
    assert_eq!(
        issuer
            .remote
            .run(&["rev-list", "--count", &reference])
            .await?
            .trim(),
        "2"
    );
    // Independent read-only inspection, never a retry of the save.
    let grant = issuer.grant(Operation::Restore).await?;
    assert_eq!(
        source.tip(&grant, &reference).await?.as_deref(),
        Some(tip.trim())
    );
    Ok(())
}
