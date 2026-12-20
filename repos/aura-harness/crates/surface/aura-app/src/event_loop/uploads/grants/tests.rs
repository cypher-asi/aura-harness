use super::*;
use crate::event_loop::uploads::deliver_local;
use aura_core_types::attachments::AttachmentKind;
use aura_exec_tools::uploads::{NewAttachment, UploadData};
use std::process::Command;

async fn stage(store: &UploadStore, bytes: &[u8]) -> Vec<AttachmentRef> {
    store
        .stage_all(
            7,
            &[NewAttachment {
                name: "Review kit.zip",
                kind: AttachmentKind::File,
                label: 1,
                media_type: "application/zip",
                data: UploadData::Bytes(bytes),
            }],
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn only_a_recipient_can_resolve_a_granted_path() {
    let hub = tempfile::tempdir().unwrap();
    let store = UploadStore::new(hub.path());
    let refs = stage(&store, b"opaque").await;
    let path = refs[0].workspace_path();
    let owner = AgentId::new([1; 32]);
    let stranger = AgentId::new([2; 32]);
    authorize_delivery(&store, owner, &refs).await.unwrap();
    let structured = serde_json::json!([path]);
    for (text, extra) in [
        (format!("Open `{path}`"), None),
        (String::new(), Some(&structured)),
    ] {
        assert_eq!(select(&store, owner, &text, extra).await.unwrap(), refs);
        assert!(select(&store, stranger, &text, extra).await.is_err());
    }
    assert!(
        select(&store, owner, "", Some(&serde_json::json!(["/etc/hosts"])))
            .await
            .is_err()
    );
    assert!(select(&store, owner, "Nothing attached", None)
        .await
        .unwrap()
        .is_empty());
}

fn command(dir: &Path, program: &str, args: &[&str]) {
    let mut command = Command::new(program);
    if program == "git" {
        crate::test_git::isolate(&mut command);
    }
    let out = command.args(args).current_dir(dir).output().unwrap();
    assert!(
        out.status.success(),
        "{program}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

// A real archive reader and independent git checkouts, not string comparisons
// against the delivery note. Run explicitly on a host with git and python3.
#[tokio::test]
#[ignore = "external smoke test: requires git and python3"]
async fn synthetic_zip_opens_in_fresh_checkout_but_unrelated_sender_is_denied() {
    let base = tempfile::tempdir().unwrap();
    let dir = base.path();
    command(dir, "git", &["init", "sender"]);
    let sender = dir.join("sender");
    command(
        &sender,
        "git",
        &[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "test",
        ],
    );
    command(dir, "git", &["clone", "--local", "sender", "recipient"]);
    let recipient = dir.join("recipient");
    let store = UploadStore::new(dir.join("hub-cache"));
    command(&sender,"python3", &["-c","import zipfile; z=zipfile.ZipFile('original.zip','w',zipfile.ZIP_DEFLATED); z.writestr('manifest.txt',b'synthetic fixture'); z.close()"]);
    let refs = stage(&store, &std::fs::read(sender.join("original.zip")).unwrap()).await;
    let sender_id = AgentId::new([1; 32]);
    authorize_delivery(&store, sender_id, &refs).await.unwrap();
    std::fs::remove_dir_all(&sender).unwrap();
    let path = refs[0].workspace_path();
    assert!(!recipient.join(&path).exists());
    let refs = select(&store, sender_id, &path, None).await.unwrap();
    let delivered = deliver_local(&store, &recipient, &refs).await;
    assert!(delivered.failed.is_empty());
    command(&recipient,"python3", &["-c","import sys,zipfile; z=zipfile.ZipFile(sys.argv[1]); assert z.testzip() is None and z.read('manifest.txt') == b'synthetic fixture'",&path]);
    assert!(select(&store, AgentId::new([3; 32]), &path, None)
        .await
        .is_err());
}
