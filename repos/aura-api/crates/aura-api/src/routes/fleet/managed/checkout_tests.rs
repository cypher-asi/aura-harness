use super::{refused_before_staging, ExecOut};

#[test]
fn only_a_definitive_pre_write_layout_refusal_allows_repair() {
    let mut out = ExecOut {
        exit_code: 22,
        stdout: b"wrong managed clone or target".to_vec(),
        stderr: b"curl: (22) HTTP error\naura-http:409\n".to_vec(),
    };
    assert!(refused_before_staging(&out));
    out.exit_code = 28;
    assert!(!refused_before_staging(&out));
    out.exit_code = 22;
    out.stderr = b"aura-http:403\n".to_vec();
    assert!(!refused_before_staging(&out));
    out.stderr = b"aura-http:409\n".to_vec();
    for text in [
        "wrong managed repository",
        "runner already staged",
        "wrong managed clone or target\n",
        "hub no longer holds the requested live lease",
    ] {
        out.stdout = text.as_bytes().to_vec();
        assert!(!refused_before_staging(&out));
    }
}

#[cfg(target_os = "linux")]
mod image {
    use super::super::LAYOUT;
    use std::{
        fs,
        io::Write,
        os::unix::fs::{symlink, MetadataExt},
        path::Path,
        process::{Command, Output, Stdio},
    };
    use tempfile::TempDir;

    const ORIGIN: &str = "https://github.com/org/project.git";
    const CURRENT: &str = "var/lib/aura-workspaces/current";

    fn fixture() -> TempDir {
        let root = tempfile::tempdir().unwrap();
        let current = root.path().join(CURRENT);
        let repo = current.join("queue/repo");
        fs::create_dir_all(&repo).unwrap();
        symlink(&current, root.path().join("workspace")).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["remote", "add", "origin", ORIGIN],
            &["config", "aura.target", "main"],
            &[
                "-c",
                "user.email=test@example.org",
                "-c",
                "user.name=Test",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-qm",
                "test",
                "--allow-empty",
            ],
            &["update-ref", "refs/remotes/origin/main", "HEAD"],
        ] {
            assert!(Command::new("git")
                .current_dir(&repo)
                .args(args)
                .status()
                .unwrap()
                .success());
        }
        root
    }

    // Only exercise the unprivileged copy on paths inside a fresh fixture.
    fn run(root: &Path, origin: &str, target: &str, legacy: bool) -> Output {
        let mut script = LAYOUT
            .replace("sudo -n ", "")
            .replace("/workspace", "@ROOT@/workspace")
            .replace("/var/lib/aura", "@ROOT@/var/lib/aura");
        assert!(!script.contains("sudo "));
        if legacy {
            script = script.replace("if test -x /usr/bin/exch;", "if false;");
        }
        let name = root.to_str().unwrap();
        assert!(name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"./_-".contains(&c)));
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(script.replace("@ROOT@", name))
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(), "{origin}\n{target}").unwrap();
        child.wait_with_output().unwrap()
    }

    #[test]
    fn repair_retains_the_same_clone_and_cannot_run_twice() {
        for legacy in [false, true] {
            let temp = fixture();
            let root = temp.path();
            let public = root.join("workspace");
            let git = public.join("queue/repo/.git");
            let before = fs::metadata(&git).unwrap().ino();
            let out = run(root, ORIGIN, "main", legacy);
            assert!(out.status.success(), "{out:?}");
            assert_eq!(out.stdout, b"ready\n");
            assert_eq!(fs::canonicalize(root.join(CURRENT)).unwrap(), public);
            assert_eq!(fs::metadata(&git).unwrap().ino(), before);
            assert!(!run(root, ORIGIN, "main", legacy).status.success());
        }
    }

    #[test]
    fn refusal_preserves_mismatched_redirected_and_used_checkouts() {
        let temp = fixture();
        let root = temp.path();
        let repo = root.join(CURRENT).join("queue/repo");
        assert!(!run(root, ORIGIN, "other", false).status.success());
        assert!(
            !run(root, "https://github.com/org/other.git", "main", false)
                .status
                .success()
        );
        fs::create_dir(repo.join(".git/aura")).unwrap();
        assert!(!run(root, ORIGIN, "main", false).status.success());
        fs::rename(&repo, root.join("saved")).unwrap();
        symlink(root.join("saved"), &repo).unwrap();
        assert!(!run(root, ORIGIN, "main", false).status.success());
        assert!(root.join("workspace").is_symlink());
        assert!(repo.join(".git/aura").is_dir());
    }
}
