//! The shell that puts the project in a snapshot builder's workspace:
//! cloned from a full bundle on a builder made from the base, or moved to
//! the build commit on one made from the project's last snapshot, from a
//! bundle of only the commits that snapshot lacks, or from none when it
//! has them all.

use super::{bad, branch, object_id, HUB_HEAD_REF, SNAPSHOT_BUNDLE};
use crate::error::CloudResult;

/// Shell run in a snapshot builder: clone the bundle uploaded to
/// [`SNAPSHOT_BUNDLE`] into the workspace and check `commit` out,
/// detached. `upstream` (`refs/remotes/origin/<branch>`, when the bundle
/// carries it) is kept, so pushes later know what `origin` has.
///
/// # Errors
///
/// When `commit` or `upstream` is not safe to run.
pub fn clone_snapshot(commit: &str, upstream: Option<&str>) -> CloudResult<String> {
    let commit = object_id(commit)?;
    let upstream = fetch_upstream(upstream)?;
    Ok(format!(
        "set -e; mkdir -p \"$AURA_WORKSPACE\"; cd \"$AURA_WORKSPACE\"; \
         git clone -q --no-checkout {SNAPSHOT_BUNDLE} .; git remote remove origin; \
         {upstream}git checkout -q --detach {commit}; \
         git update-ref {HUB_HEAD_REF} {commit}; rm -f {SNAPSHOT_BUNDLE}"
    ))
}

/// [`clone_snapshot`] for a builder made from the project's last
/// snapshot: the bundle's commits (all of them, or only those the
/// snapshot lacks) go into the workspace it already has, `commit` is
/// checked out over it, and what the last build left is kept for the
/// next (ignored files and `target`) while anything else untracked goes.
///
/// # Errors
///
/// When `commit` or `upstream` is not safe to run.
pub fn update_snapshot(commit: &str, upstream: Option<&str>) -> CloudResult<String> {
    let commit = object_id(commit)?;
    let upstream = fetch_upstream(upstream)?;
    Ok(format!(
        "set -e; cd \"$AURA_WORKSPACE\"; git bundle unbundle {SNAPSHOT_BUNDLE} >/dev/null; \
         {upstream}git checkout -q -f --detach {commit}; git clean -fdq -e /target; \
         git update-ref {HUB_HEAD_REF} {commit}; rm -f {SNAPSHOT_BUNDLE}"
    ))
}

/// [`update_snapshot`] with no bundle, for a workspace that already has
/// `commit`: it is checked out, and `upstream`, when given, set to it.
///
/// # Errors
///
/// When `commit` or `upstream` is not safe to run.
pub fn update_snapshot_in_place(commit: &str, upstream: Option<&str>) -> CloudResult<String> {
    let commit = object_id(commit)?;
    let upstream = match upstream {
        Some(name) => format!("git update-ref {} {commit}; ", upstream_ref(name)?),
        None => String::new(),
    };
    Ok(format!(
        "set -e; cd \"$AURA_WORKSPACE\"; git checkout -q -f --detach {commit}; \
         git clean -fdq -e /target; {upstream}git update-ref {HUB_HEAD_REF} {commit}"
    ))
}

/// Shell that takes `upstream` (`refs/remotes/origin/<branch>`) from the
/// snapshot bundle as it is; none without one.
fn fetch_upstream(upstream: Option<&str>) -> CloudResult<String> {
    let Some(name) = upstream else {
        return Ok(String::new());
    };
    let name = upstream_ref(name)?;
    Ok(format!("git fetch -q {SNAPSHOT_BUNDLE} '+{name}:{name}'; "))
}

/// `name`, checked to be `refs/remotes/origin/<branch>`.
fn upstream_ref(name: &str) -> CloudResult<&str> {
    let short = name
        .strip_prefix("refs/remotes/origin/")
        .ok_or_else(|| bad("upstream", name))?;
    branch(short)?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::test_git::{command, git};

    const SHA: &str = "e91dfbe90eb7b51f7b0459ce0c829d439a150396";
    const UPSTREAM: &str = "refs/remotes/origin/main";

    #[test]
    fn only_plain_values_reach_a_snapshot_script() {
        assert!(clone_snapshot(SHA, Some("refs/heads/main")).is_err());
        assert!(clone_snapshot(SHA, Some("refs/remotes/origin/a'b")).is_err());
        assert!(update_snapshot(SHA, Some("refs/heads/main")).is_err());
        assert!(update_snapshot("HEAD; id", None).is_err());
        assert!(update_snapshot_in_place(SHA, Some("refs/remotes/origin/$(id)")).is_err());
        assert!(update_snapshot_in_place("HEAD; id", None).is_err());
    }

    /// `rev` in the repo at `dir`.
    fn rev(dir: &Path, rev: &str) -> String {
        let out = command()
            .arg("-C")
            .arg(dir)
            .args(["rev-parse", rev])
            .output()
            .expect("rev-parse");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// Commit `file` with `text` in `hub` and point its upstream there.
    fn commit(hub: &Path, file: &str, text: &str) -> String {
        std::fs::write(hub.join(file), text).expect("write");
        git(hub, &["add", "-A"]);
        git(hub, &["commit", "-qm", text]);
        let head = rev(hub, "HEAD");
        git(hub, &["update-ref", UPSTREAM, &head]);
        head
    }

    /// Run `script` in workspace `ws`, its bundle at `bundle`.
    fn run(script: &str, ws: &Path, bundle: &Path) {
        let script = script.replace(SNAPSHOT_BUNDLE, &bundle.display().to_string());
        let out = std::process::Command::new("sh")
            .args(["-c", &script])
            .env("AURA_WORKSPACE", ws)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .expect("sh");
        assert!(
            out.status.success(),
            "{script}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// A first commit in `hub`, cloned into workspace `ws` through
    /// `bundle`, as a build on the base does; returns the commit.
    fn cloned(hub: &Path, ws: &Path, bundle: &Path) -> String {
        git(hub, &["init", "-q"]);
        let first = commit(hub, "a.txt", "one");
        let path = bundle.display().to_string();
        git(hub, &["bundle", "create", "-q", &path, UPSTREAM]);
        run(
            &clone_snapshot(&first, Some(UPSTREAM)).expect("script"),
            ws,
            bundle,
        );
        first
    }

    #[test]
    fn a_workspace_moves_on_with_only_the_new_commits_or_none() {
        let hub = tempfile::tempdir().expect("hub");
        let ws = tempfile::tempdir().expect("ws");
        let bundles = tempfile::tempdir().expect("bundles");
        let bundle = bundles.path().join("project.bundle");
        let first = cloned(hub.path(), ws.path(), &bundle);

        let second = commit(hub.path(), "a.txt", "two");
        let thin = crate::delta::bundle_since_rev(hub.path(), UPSTREAM, &first)
            .expect("bundle")
            .expect("one new commit");
        std::fs::write(&bundle, thin).expect("write");
        std::fs::create_dir_all(ws.path().join("target")).expect("mkdir");
        std::fs::write(ws.path().join("target/kept"), "built").expect("write");
        std::fs::write(ws.path().join("stray.txt"), "x").expect("write");
        run(
            &update_snapshot(&second, Some(UPSTREAM)).expect("script"),
            ws.path(),
            &bundle,
        );
        assert_eq!(rev(ws.path(), "HEAD"), second);
        assert_eq!(rev(ws.path(), UPSTREAM), second);
        assert!(ws.path().join("target/kept").is_file(), "build output kept");
        assert!(!ws.path().join("stray.txt").exists(), "untracked files go");
        assert!(
            crate::delta::bundle_since_rev(hub.path(), UPSTREAM, &second)
                .expect("bundle")
                .is_none()
        );

        run(
            &update_snapshot_in_place(&first, Some(UPSTREAM)).expect("script"),
            ws.path(),
            &bundle,
        );
        assert_eq!(rev(ws.path(), "HEAD"), first);
        assert_eq!(rev(ws.path(), UPSTREAM), first);
        assert_eq!(rev(ws.path(), HUB_HEAD_REF), first);
    }
}
