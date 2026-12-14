//! Disposable and unrelated Git roots. Run the node implementation for every
//! call, dropping a reply only after the operation reached the other side.
use super::*;
use aura_exec_tools::assets::{execute, PART};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use std::{fs, process::Command};
use tempfile::{tempdir, TempDir};

const MODEL: &str = "assets/scene/mesh.bin";
const TEXTURE: &str = "assets/textures/albedo.png";
const SENDER: AgentId = AgentId::new([1; 32]);
const RENDERER: AgentId = AgentId::new([2; 32]);

#[derive(Default)]
struct Calls {
    parts: Vec<u64>,
    drop_next: bool,
    bad_receipt: bool,
}

struct Node {
    root: TempDir,
    calls: Mutex<Calls>,
}

#[allow(clippy::unwrap_used)] // Disposable Git fixture setup.
impl Node {
    fn new() -> Self {
        let root = tempdir().unwrap();
        assert!(Command::new("git")
            .args(["init", "-q"])
            .current_dir(root.path())
            .status()
            .unwrap()
            .success());
        fs::write(root.path().join(".gitignore"), "/assets/\n").unwrap();
        Self {
            root,
            calls: Mutex::default(),
        }
    }

    fn write(&self, path: &str, data: &[u8]) {
        let target = self.root.path().join(path);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, data).unwrap();
    }

    async fn offer(&self, hub: &Path) -> Transfer<String> {
        stage_from(
            self,
            hub,
            SENDER,
            RENDERER,
            vec![TEXTURE.into(), MODEL.into()],
        )
        .await
    }
}

#[async_trait]
impl Workspace for Node {
    async fn call(&self, request: Request) -> Transfer<Reply> {
        let mut calls = self.calls.lock();
        let part = match &request {
            Request::Read { offset, .. } | Request::Append { offset, .. } => Some(*offset),
            _ => None,
        };
        let finish = matches!(request, Request::Finish { .. });
        let mut reply = execute(self.root.path(), &request)?;
        if let Some(offset) = part {
            calls.parts.push(offset);
            if calls.drop_next && calls.parts.len() == 2 {
                calls.drop_next = false;
                return Err(Error::Workspace("disconnected".into()));
            }
        }
        if finish && calls.bad_receipt {
            if let Reply::Identity { file } = &mut reply {
                file.sha256 = "f".repeat(64);
            }
        }
        Ok(reply)
    }
}

#[tokio::test]
async fn interrupted_upload_and_pull_resume_and_a_move_requires_fresh_verification() {
    let hub = tempdir().unwrap();
    let source = Node::new();
    let model = vec![37; 11 * PART + 41];
    source.write(MODEL, &model);
    source.write(TEXTURE, b"sample");
    source.write("assets/not-selected.bin", b"must stay here");
    source.calls.lock().drop_next = true;
    assert!(matches!(
        source.offer(hub.path()).await,
        Err(Error::Workspace(_))
    ));
    let id = source.offer(hub.path()).await.unwrap();
    assert_eq!(
        source.calls.lock().parts[2],
        PART as u64,
        "only the acknowledged prefix is cached"
    );
    drop(source);
    let destination = Node::new();
    destination.calls.lock().drop_next = true;
    assert!(matches!(
        restore_to(&destination, hub.path(), RENDERER, &id).await,
        Err(Error::Workspace(_))
    ));
    assert!(!destination.root.path().join(MODEL).exists());
    let files = restore_to(&destination, hub.path(), RENDERER, &id)
        .await
        .unwrap();
    assert_eq!(
        destination.calls.lock().parts[2],
        2 * PART as u64,
        "the write landed even though the reply was lost"
    );
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].size, model.len() as u64);
    assert_eq!(files[0].sha256, hex::encode(Sha256::digest(&model)));
    assert_eq!(files[1].size, 6);
    assert_eq!(files[1].sha256, hex::encode(Sha256::digest(b"sample")));
    drop(destination);
    verify_after_move(hub.path(), &id, &files, &model).await;
}

#[allow(clippy::unwrap_used)] // Assertions on a fresh fixture, after removing both nodes.
async fn verify_after_move(root: &Path, id: &str, files: &[Asset], model: &[u8]) {
    let replacement = Node::new();
    assert_eq!(
        restore_to(&replacement, root, RENDERER, id).await.unwrap(),
        files
    );
    assert_eq!(
        fs::read(replacement.root.path().join(MODEL)).unwrap(),
        model
    );
    assert_eq!(
        fs::read(replacement.root.path().join(TEXTURE)).unwrap(),
        b"sample"
    );
    assert!(!replacement
        .root
        .path()
        .join("assets/not-selected.bin")
        .exists());
}

#[tokio::test]
async fn only_the_named_recipient_can_pull_even_with_the_id() {
    let hub = tempdir().unwrap();
    let source = Node::new();
    source.write(MODEL, b"model");
    source.write(TEXTURE, b"texture");
    let id = source.offer(hub.path()).await.unwrap();
    let expected = inspect(hub.path(), RENDERER, &id).await.unwrap();
    assert_eq!(expected.sender, SENDER.to_hex());
    let intruder = Node::new();
    for agent in [AgentId::new([3; 32]), SENDER] {
        assert!(inspect(hub.path(), agent, &id).await.is_err());
        assert!(restore_to(&intruder, hub.path(), agent, &id).await.is_err());
    }
    assert!(inspect(hub.path(), RENDERER, "../private").await.is_err());
    assert!(!intruder.root.path().join("assets").exists());
    let bundle = Bundle::load(hub.path(), RENDERER, &id).await.unwrap();
    let _hold = bundle.lock().await.unwrap();
    assert!(restore_to(&intruder, hub.path(), RENDERER, &id)
        .await
        .is_err());
}

#[tokio::test]
async fn neither_corrupt_bytes_nor_a_wrong_receipt_count() {
    let hub = tempdir().unwrap();
    let source = Node::new();
    source.write(MODEL, b"model");
    source.write(TEXTURE, b"texture");
    let id = source.offer(hub.path()).await.unwrap();
    let bundle = Bundle::load(hub.path(), RENDERER, &id).await.unwrap();
    fs::write(bundle.object(0), b"wrong").unwrap();
    let destination = Node::new();
    assert!(restore_to(&destination, hub.path(), RENDERER, &id)
        .await
        .is_err());
    assert!(!destination.root.path().join(MODEL).exists());
    fs::write(bundle.object(0), b"model").unwrap();
    destination.calls.lock().bad_receipt = true;
    assert!(matches!(
        restore_to(&destination, hub.path(), RENDERER, &id).await,
        Err(Error::Mismatch(_))
    ));
    destination.calls.lock().bad_receipt = false;
    assert!(restore_to(&destination, hub.path(), RENDERER, &id)
        .await
        .is_ok());
}
