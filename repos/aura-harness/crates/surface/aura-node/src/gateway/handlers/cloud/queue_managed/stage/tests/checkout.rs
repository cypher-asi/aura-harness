//! Git resolves the published image's fixed /workspace link to its
//! physical path. The clone must still match every other destination pin.
use super::*;
use std::os::unix::fs::symlink;
use std::process::Command;

fn identity() -> ManagedRunner {
    ManagedRunner {
        name: "queue".into(),
        instance_id: "vm1".into(),
        repository: "acme/app".into(),
        repository_id: 7,
        target: "main".into(),
        build: "test".into(),
        process_id: "current".into(),
        staged: Default::default(),
    }
}

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
}

fn checkout(workspace: &Path) -> PathBuf {
    let repo = workspace.join("queue/repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "--quiet", "-b", "main"]);
    git(
        &repo,
        &["remote", "add", "origin", "https://github.com/acme/app.git"],
    );
    git(&repo, &["config", "--local", "aura.target", "main"]);
    repo
}

#[tokio::test]
async fn accepts_the_published_image_alias_and_legacy_directories() {
    for alias in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let workspace = root.join("workspace");
        let physical = if alias {
            let current = root.join("var/lib/aura-workspaces/current");
            std::fs::create_dir_all(&current).unwrap();
            symlink(&current, &workspace).unwrap();
            current
        } else {
            workspace.clone()
        };
        checkout(&workspace);
        let (spec, repo, _) = destination(&identity(), &root).await.unwrap();
        assert_eq!(spec.repo, physical.join("queue/repo"));
        assert_eq!(spec.work, physical.join("queue/work"));
        assert_eq!(repo.top, spec.repo);
        assert_eq!(repo.common, spec.repo.join(".git"));
        assert_eq!(spec.repository_id, Some(7));
        assert!(!repo.queue_dir().exists());
    }
}

#[tokio::test]
async fn refuses_other_workspace_links_and_redirected_clones() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let workspace = root.join("workspace");
    let other = root.join("other");
    let repo = checkout(&other);
    symlink(&other, &workspace).unwrap();
    assert!(destination(&identity(), &root).await.is_err());
    std::fs::remove_file(&workspace).unwrap();
    std::fs::create_dir_all(workspace.join("queue")).unwrap();
    symlink(&repo, workspace.join("queue/repo")).unwrap();
    assert!(destination(&identity(), &root).await.is_err());
    std::fs::remove_file(workspace.join("queue/repo")).unwrap();
    std::fs::create_dir(workspace.join("queue/repo")).unwrap();
    symlink(repo.join(".git"), workspace.join("queue/repo/.git")).unwrap();
    assert!(destination(&identity(), &root).await.is_err());
}

#[tokio::test]
async fn stage_still_requires_its_own_origin_and_explicit_target() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let repo = checkout(&root.join("workspace"));
    let mut expected = identity();
    expected.repository = "other/app".into();
    assert!(destination(&expected, &root).await.is_err());
    expected = identity();
    git(&repo, &["config", "--local", "aura.target", "elsewhere"]);
    assert!(destination(&expected, &root).await.is_err());
    git(&repo, &["config", "--local", "--unset", "aura.target"]);
    assert!(destination(&expected, &root).await.is_err());
}
