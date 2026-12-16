use super::*;
use sha2::{Digest, Sha256};
use std::{
    fs,
    os::unix::{fs::symlink, net::UnixListener},
    process::Command,
};
use tempfile::TempDir;

fn git(root: &Path, args: &[&str]) -> io::Result<()> {
    let output = Command::new("/usr/bin/git")
        .current_dir(root)
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .args(args)
        .output()?;
    assert!(output.status.success(), "{output:?}");
    Ok(())
}

fn workspace() -> io::Result<TempDir> {
    let tmp = tempfile::tempdir()?;
    git(tmp.path(), &["init", "-q"])?;
    fs::write(tmp.path().join(".gitignore"), "data/\n*.bin\n!public.bin\n")?;
    Ok(tmp)
}

fn asset(path: &str, bytes: &[u8]) -> Asset {
    Asset {
        path: path.into(),
        size: bytes.len() as u64,
        sha256: format!("{:x}", Sha256::digest(bytes)),
    }
}

fn begin(root: &Path, file: &Asset) -> io::Result<u64> {
    let Reply::Offset { offset } = execute(root, Request::Begin { file: file.clone() })? else {
        panic!("expected offset");
    };
    Ok(offset)
}

fn append(root: &Path, file: &Asset, offset: u64, bytes: &[u8]) -> io::Result<u64> {
    let request = Request::Append {
        file: file.clone(),
        offset,
        data: encode(bytes),
    };
    let Reply::Offset { offset } = execute(root, request)? else {
        panic!("expected offset")
    };
    Ok(offset)
}

#[test]
fn bounded_read_resume_and_retry() -> io::Result<()> {
    let src = workspace()?;
    let dst = workspace()?;
    let root = dst.path();
    let bytes = vec![42; PART + 3];
    let path = "data/dir/a.bin";
    fs::create_dir_all(src.path().join("data/dir"))?;
    fs::write(src.path().join(path), &bytes)?;
    let Reply::Identity { file } = execute(src.path(), Request::Inspect { path: path.into() })?
    else {
        panic!("expected identity")
    };
    assert_eq!(file, asset(path, &bytes));
    assert_eq!(begin(root, &file)?, 0);
    let read = |offset| {
        execute(
            src.path(),
            Request::Read {
                path: path.into(),
                offset,
            },
        )
    };
    assert!(read(file.size + 1).is_err());
    for (i, chunk) in bytes.chunks(PART).enumerate() {
        let offset = (i * PART) as u64;
        let Reply::Part { data } = read(offset)? else {
            panic!("expected part")
        };
        assert_eq!(decode(&data)?, chunk);
        let end = offset + chunk.len() as u64;
        assert_eq!(append(root, &file, offset, chunk)?, end);
        assert!(append(root, &file, offset, chunk).is_err());
        assert!(!root.join(path).exists());
        assert_eq!(begin(root, &file)?, end);
    }
    for _ in 0..2 {
        let reply = execute(root, Request::Finish { file: file.clone() })?;
        assert!(matches!(reply, Reply::Identity { file: actual } if actual == file));
        assert_eq!(begin(root, &file)?, file.size);
    }
    assert_eq!(fs::read(root.join(path))?, bytes);
    Ok(())
}

#[test]
fn corruption_recovers_and_conflicts_never_clobber() -> io::Result<()> {
    let tmp = workspace()?;
    let root = tmp.path();
    let file = asset("payload.bin", b"abc");
    let finish = || execute(root, Request::Finish { file: file.clone() });
    assert_eq!(begin(root, &file)?, 0);
    assert!(append(root, &file, 0, b"long").is_err());
    assert!(append(root, &file, 0, b"").is_err());
    assert_eq!(append(root, &file, 0, b"x")?, 1);
    assert!(finish().is_err());
    assert_eq!(begin(root, &file)?, 1);
    assert_eq!(append(root, &file, 1, b"yz")?, 3);
    assert!(finish().is_err());
    assert!(!root.join(&file.path).exists());
    assert_eq!(begin(root, &file)?, 0);
    append(root, &file, 0, b"abc")?;
    fs::write(root.join(&file.path), b"old")?;
    assert!(finish().is_err());
    assert!(begin(root, &file).is_err());
    assert_eq!(fs::read(root.join(&file.path))?, b"old");
    let empty = asset("zero.bin", b"");
    assert_eq!(begin(root, &empty)?, 0);
    execute(root, Request::Finish { file: empty })?;
    assert_eq!(fs::metadata(root.join("zero.bin"))?.len(), 0);
    Ok(())
}

#[test]
fn both_ends_enforce_git_and_file_policy() -> io::Result<()> {
    let tmp = workspace()?;
    let root = tmp.path();
    fs::create_dir(root.join("data"))?;
    for name in [
        "plain",
        "public.bin",
        "data/tracked",
        "data/hard",
        "data/.env",
        "data/aws-credentials",
        "data/id_rsa",
        "data/tls.PEM",
        "data/good",
    ] {
        fs::write(root.join(name), b"abc")?;
    }
    git(root, &["add", "-f", "--", "data/tracked"])?;
    fs::hard_link(root.join("data/hard"), root.join("alias"))?;
    symlink("good", root.join("data/link"))?;
    symlink(".", root.join("data/sub"))?;
    let _socket = UnixListener::bind(root.join("data/socket"))?;
    for path in [
        "plain",
        "public.bin",
        "data/tracked",
        "data/hard",
        "data/.env",
        "data/aws-credentials",
        "data/id_rsa",
        "data/tls.PEM",
        "data/link",
        "data/sub/good",
        "data/socket",
        "data/../data/good",
        "data//good",
        "data/./good",
        "data/*",
        "/data/good",
        "data/",
        "data",
    ] {
        assert!(
            execute(root, Request::Inspect { path: path.into() }).is_err(),
            "{path}"
        );
        assert!(begin(root, &asset(path, b"abc")).is_err(), "{path}");
    }
    fs::remove_file(root.join("data/tracked"))?;
    assert!(begin(root, &asset("data/tracked", b"abc")).is_err());
    Ok(())
}

#[test]
fn a_partial_transfer_never_enters_a_git_checkpoint() -> io::Result<()> {
    let tmp = workspace()?;
    let root = tmp.path();
    fs::write(root.join(".gitignore"), "*.bin\nonly-this.dat\n")?;
    // Exact filename alone would leave the partial visible to git add -A.
    assert!(begin(root, &asset("only-this.dat", b"bytes")).is_err());
    let file = asset("scene.bin", b"bytes");
    begin(root, &file)?;
    append(root, &file, 0, b"by")?;
    git(root, &["add", "-A"])?;
    let names = Command::new("/usr/bin/git")
        .current_dir(root)
        .arg("ls-files")
        .output()?;
    assert!(names.status.success());
    assert_eq!(names.stdout, b".gitignore\n");
    Ok(())
}
