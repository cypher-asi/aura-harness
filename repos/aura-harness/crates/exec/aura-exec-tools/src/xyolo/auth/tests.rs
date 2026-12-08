use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::{
    fs,
    os::unix::{
        fs::{symlink, PermissionsExt},
        net::UnixStream,
    },
};
use tempfile::tempdir;

const MACHINE: &str = "0123456789abcdef0123456789abcdef";

fn signer() -> Ed25519KeyPair {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap()
}

#[test]
fn one_run_only_for_this_owner_and_exact_context() {
    let root = Path::new("/runner/aura-xyolo");
    let workspace = Path::new("/work/quote\" slash\\");
    let fresh = || challenge(1234, MACHINE, root, workspace).unwrap();
    let message = fresh();
    let fields: serde_json::Value = serde_json::from_str(&message).unwrap();
    assert_eq!(fields["uid"], 1234);
    assert_eq!(fields["purpose"], "aura-xyolo-one-run-v1");
    assert_eq!(fields["root"], root.to_str().unwrap());
    assert_eq!(fields["workspace"], workspace.to_str().unwrap());
    assert_eq!(fields["machine_id"], MACHINE);
    assert!(decoded::<32>(fields["nonce"].as_str().unwrap().as_bytes()).is_ok());

    let owner = signer();
    let key = owner.public_key().as_ref().try_into().unwrap();
    let sign = |pair: &Ed25519KeyPair| STANDARD.encode(pair.sign(message.as_bytes()).as_ref());
    let sig = sign(&owner);
    assert!(verify(key, &message, sig.as_bytes()).is_ok());
    assert!(verify(key, &fresh(), sig.as_bytes()).is_err());
    assert!(verify(key, &message, sign(&signer()).as_bytes()).is_err());
    assert!(verify(key, &message, b"!").is_err());
    assert!(verify(key, &message, STANDARD.encode([0; 63]).as_bytes()).is_err());
    for unsafe_path in ["/line\nbreak", "/esc\x1b[31m", "/bidi\u{202e}"] {
        assert!(challenge(1234, MACHINE, Path::new(unsafe_path), workspace).is_err());
    }
    assert!(challenge(1234, "bad", root, workspace).is_err());
}

#[test]
fn trust_chain_checks_files_and_ancestors() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("keys");
    fs::create_dir(&dir).unwrap();
    let key = dir.join("1234.pub");
    let public = STANDARD.encode(signer().public_key().as_ref());
    fs::write(&key, format!("{public}\n")).unwrap();
    let load = |owner, directory| {
        let anchor = open(tmp.path(), DIR, Mode::empty()).unwrap();
        protected_line(anchor, &[directory], "1234.pub", owner)
    };
    let uid = geteuid().as_raw();
    assert_eq!(load(uid, "keys").unwrap(), public);
    assert!(load(uid ^ 1, "keys").is_err());
    for path in [&key, &dir] {
        let perms = fs::metadata(path).unwrap().permissions();
        fs::set_permissions(path, fs::Permissions::from_mode(0o777)).unwrap();
        assert!(load(uid, "keys").is_err());
        fs::set_permissions(path, perms).unwrap();
    }
    symlink(&dir, tmp.path().join("alias")).unwrap();
    assert!(load(uid, "alias").is_err());
    fs::rename(&key, dir.join("original")).unwrap();
    symlink("original", key).unwrap();
    assert!(load(uid, "keys").is_err());
}

#[test]
fn canonical_workspace_and_uid_policy() {
    assert!(runner_uid(0, 0).is_err());
    assert!(runner_uid(0, 1234).is_err());
    assert!(runner_uid(1234, 0).is_err());
    assert_eq!(runner_uid(1234, 1234).unwrap(), 1234);
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("aura-xyolo");
    let subdir = root.join("sub");
    fs::create_dir_all(&subdir).unwrap();
    let alias = tmp.path().join("alias");
    symlink(&subdir, &alias).unwrap();
    for bad in [alias.as_path(), &root, tmp.path()] {
        assert!(workspace_for(&root, bad).is_err());
    }
    let other = tmp.path().join("aura-xyolo-other");
    fs::create_dir(&other).unwrap();
    assert_eq!(
        workspace_for(&root, &other).unwrap(),
        other.canonicalize().unwrap()
    );
}

#[test]
fn response_is_bounded_even_without_a_newline() {
    let (reader, mut writer) = UnixStream::pair().unwrap();
    reader.set_nonblocking(true).unwrap();
    let file = File::from(OwnedFd::from(reader));
    let deadline = || Instant::now() + Duration::from_secs(1);
    writer.write_all(&[b'A'; 89]).unwrap();
    assert!(response(&file, deadline()).is_err());
    writer.write_all(b"short\n").unwrap();
    assert!(response(&file, deadline()).is_err());
    writer.write_all(&[b'A'; 88]).unwrap();
    writer.write_all(b"\n").unwrap();
    assert_eq!(response(&file, deadline()).unwrap(), [b'A'; 88]);
    writer.write_all(&[b'A'; 88]).unwrap();
    assert_eq!(
        response(&file, Instant::now() + Duration::from_millis(10))
            .unwrap_err()
            .kind(),
        io::ErrorKind::TimedOut
    );
}
