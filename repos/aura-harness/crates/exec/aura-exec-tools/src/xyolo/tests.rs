use super::*;
use std::{
    fs,
    os::unix::fs::{symlink, PermissionsExt},
    path::PathBuf,
};
use tempfile::TempDir;

fn fixture() -> io::Result<(TempDir, PathBuf)> {
    let parent = TempDir::new()?;
    let root = parent.path().join("aura-xyolo");
    fs::create_dir(&root)?;
    for path in [parent.path(), &root] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok((parent, root))
}

#[tokio::test]
async fn exchange_file_tools_round_trip_and_reject_invalid_calls(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::{Sandbox, ToolContext};
    use serde_json::json;

    let (_parent, root) = fixture()?;
    let workspace = TempDir::new()?;
    let ctx = ToolContext::new(Sandbox::new(workspace.path())?, Default::default());
    let tools = XyoloGrant::acquire_at_startup(&root)?.into_isolated_tools();
    let create = tools
        .iter()
        .find(|t| t.name() == "xyolo_create_file")
        .ok_or("missing create tool")?;
    let read = tools
        .iter()
        .find(|t| t.name() == "xyolo_read_file")
        .ok_or("missing read tool")?;

    let content = "é".repeat(XyoloGrant::MAX_BYTES / 2);
    let created = create
        .execute(&ctx, json!({"name":"note", "content":content}))
        .await?;
    assert!(created.ok);
    assert!(create
        .execute(&ctx, json!({"name":"note", "content":"replacement"}))
        .await
        .is_err());
    let result = read.execute(&ctx, json!({"name":"note"})).await?;
    assert!(result.ok);
    assert_eq!(result.stdout.as_ref(), content.as_bytes());

    let oversized = create
        .execute(&ctx, json!({"name":"large", "content": content + "!"}))
        .await;
    assert!(matches!(
        oversized,
        Err(crate::error::ToolError::InvalidArguments(_))
    ));
    assert!(!root.join("large").exists());
    fs::write(root.join("binary"), [0xff])?;
    assert!(matches!(
        read.execute(&ctx, json!({"name":"binary"})).await,
        Err(crate::error::ToolError::InvalidArguments(_))
    ));
    Ok(())
}

#[test]
fn pinned_after_path_replacement() {
    let (parent, root) = fixture().unwrap();
    let grant = XyoloGrant::acquire_at_startup(&root).unwrap();
    let moved = parent.path().join("moved");
    fs::rename(&root, &moved).unwrap();
    fs::create_dir(&root).unwrap();
    fs::write(root.join("result.bin"), b"replacement").unwrap();
    let data = vec![255; XyoloGrant::MAX_BYTES];
    grant.create_file("result.bin", &data).unwrap();
    assert_eq!(grant.read_file("result.bin").unwrap(), data);
    assert_eq!(fs::read(moved.join("result.bin")).unwrap(), data);
    assert_eq!(fs::read(root.join("result.bin")).unwrap(), b"replacement");
    assert!(grant.create_file("result.bin", b"overwrite").is_err());
}

#[test]
fn rejects_links_nonfiles_paths_and_oversize() {
    let (parent, root) = fixture().unwrap();
    let grant = XyoloGrant::acquire_at_startup(&root).unwrap();
    let outside = parent.path().join("outside");
    fs::write(&outside, b"unchanged").unwrap();
    symlink(&outside, root.join("symbolic")).unwrap();
    fs::hard_link(&outside, root.join("hard")).unwrap();
    fs::create_dir(root.join("sub")).unwrap();
    rustix::fs::mkfifoat(rustix::fs::CWD, root.join("fifo"), rustix::fs::Mode::RUSR).unwrap();
    for name in [
        "symbolic",
        "hard",
        "sub",
        "fifo",
        "../outside",
        "/etc/passwd",
        "sub/foo",
        "sub\\foo",
        "",
        ".",
        "..",
        "a\0b",
    ] {
        assert!(grant.read_file(name).is_err());
        assert!(grant.create_file(name, b"changed").is_err());
    }
    assert_eq!(fs::read(outside).unwrap(), b"unchanged");
    let big = vec![0; XyoloGrant::MAX_BYTES + 1];
    assert!(grant.create_file("too-big", &big).is_err());
    assert!(!root.join("too-big").exists());
    fs::write(root.join("too-big"), big).unwrap();
    assert!(grant.read_file("too-big").is_err());
}

#[test]
fn rejects_unsafe_roots() {
    let (parent, root) = fixture().unwrap();
    for bad in ["/", "/etc", "/tmp", "aura-xyolo", "/aura-xyolo"] {
        assert!(XyoloGrant::acquire_at_startup(Path::new(bad)).is_err());
    }
    assert!(XyoloGrant::acquire_at_startup(&root.join("../aura-xyolo")).is_err());
    let alias = parent.path().join("alias");
    symlink(parent.path(), &alias).unwrap();
    assert!(XyoloGrant::acquire_at_startup(&alias.join("aura-xyolo")).is_err());
    for path in [root.as_path(), parent.path()] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(XyoloGrant::acquire_at_startup(&root).is_err());
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    fs::remove_dir(&root).unwrap();
    symlink(parent.path(), &root).unwrap();
    assert!(XyoloGrant::acquire_at_startup(&root).is_err());
}
