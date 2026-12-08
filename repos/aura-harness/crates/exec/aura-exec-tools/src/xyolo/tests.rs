use super::*;
use std::{
    fs,
    os::unix::fs::{symlink, PermissionsExt},
    path::PathBuf,
};
use tempfile::TempDir;

fn fixture() -> (TempDir, PathBuf) {
    let parent = TempDir::new().unwrap();
    let root = parent.path().join("aura-xyolo");
    fs::create_dir(&root).unwrap();
    for path in [parent.path(), &root] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    (parent, root)
}

#[test]
fn pinned_after_path_replacement() {
    let (parent, root) = fixture();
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
    let (parent, root) = fixture();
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
    let (parent, root) = fixture();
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
