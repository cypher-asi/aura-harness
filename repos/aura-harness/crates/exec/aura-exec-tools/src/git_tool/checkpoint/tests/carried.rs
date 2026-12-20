//! Checkpoints of work brought into a repository from a workspace that
//! can't push: saved, chained and restored like a workspace's own, with
//! the repository they are saved from left as it was.

use super::*;

const BRANCH: &str = "aura/task-ab12";

/// A machine's workspace on [`BRANCH`] and the project its work is saved
/// from, both clones of the fixture's `origin`.
struct Places {
    machine: PathBuf,
    project: PathBuf,
}

fn places(fixture: &Fixture) -> Places {
    let machine = fixture.clone_as("machine");
    git(&machine, &["checkout", "-q", "-b", BRANCH]);
    Places {
        machine,
        project: fixture.clone_as("project"),
    }
}

impl Places {
    /// The machine's branch tip and working tree, brought into the
    /// project as a hub does: under a ref that is no branch.
    fn carry(&self) -> Carried {
        git(&self.machine, &["add", "-A"]);
        let tree = git(&self.machine, &["write-tree"]);
        let head = git(&self.machine, &["rev-parse", "HEAD"]);
        let carrier = git(
            &self.machine,
            &["commit-tree", &tree, "-p", &head, "-m", "carrier"],
        );
        git(&self.machine, &["update-ref", "refs/carrier", &carrier]);
        git(&self.machine, &["reset", "-q"]);
        let from = self.machine.to_str().unwrap();
        let spec = "+refs/carrier:refs/aura-cloud/carried/test";
        git(&self.project, &["fetch", "-q", "--no-tags", from, spec]);
        Carried {
            branch: BRANCH.to_string(),
            head,
            tree,
            left_out: Vec::new(),
        }
    }
}

#[tokio::test]
async fn carried_work_is_saved_and_restores_in_a_fresh_workspace() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let at = places(&fixture);
    write(&at.machine, "src/step.rs", "// a commit nobody pushed\n");
    commit_all(&at.machine, "step");
    write(&at.machine, "README.md", "half-written docs\n");
    write(&at.machine, "scratch/plan.md", "next: finish\n");
    write(&at.project, "users.txt", "the user's own edit\n");
    let before = git(&at.project, &["status", "--porcelain"]);
    let carried = at.carry();

    let saved = checkpoint_carried(&at.project, &request(1_000), &carried)
        .await
        .expect("saved");

    let refname = wip_ref(MEMBER, BRANCH);
    assert_eq!(saved.refname, refname);
    assert_eq!(git(&fixture.origin, &["rev-parse", &refname]), saved.sha);
    let first_parent = format!("{}^1", saved.sha);
    assert_eq!(
        git(&fixture.origin, &["rev-parse", &first_parent]),
        carried.head
    );
    assert_eq!(
        (saved.head.as_str(), saved.tree.as_str()),
        (carried.head.as_str(), carried.tree.as_str())
    );
    assert_eq!(saved.ahead.len(), 1, "{:?}", saved.ahead);
    assert_eq!(saved.dirty, ["M  README.md", "A  scratch/plan.md"]);
    assert!(saved.skipped.is_empty() && !saved.unchanged, "{saved:?}");
    // The repository it was saved from is as the user left it.
    assert_eq!(git(&at.project, &["status", "--porcelain"]), before);
    assert_eq!(
        git(&at.project, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "main"
    );
    assert_eq!(git(&at.project, &["branch", "--list", "aura/*"]), "");
    assert_eq!(git(&fixture.origin, &["branch", "--list", "aura/*"]), "");

    let new = fixture.clone_as("new-machine");
    let restored = restore(&new, MEMBER).await;
    assert_eq!(restored.state, RestoreState::Restored, "{restored:?}");
    assert_eq!(restored.sha.as_deref(), Some(saved.sha.as_str()));
    assert_eq!(git(&new, &["rev-parse", "HEAD"]), carried.head);
    assert_eq!(git(&new, &["rev-parse", "--abbrev-ref", "HEAD"]), BRANCH);
    assert_eq!(read(&new, "src/step.rs"), "// a commit nobody pushed\n");
    assert_eq!(read(&new, "README.md"), "half-written docs\n");
    assert_eq!(read(&new, "scratch/plan.md"), "next: finish\n");
}

#[tokio::test]
async fn a_repeat_is_unchanged_and_new_work_is_chained_onto_the_last() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let at = places(&fixture);
    write(&at.machine, "notes.md", "one\n");
    let first = checkpoint_carried(&at.project, &request(1_000), &at.carry())
        .await
        .expect("saved");

    let again = checkpoint_carried(&at.project, &request(2_000), &at.carry())
        .await
        .expect("saved");
    assert!(again.unchanged, "{again:?}");
    assert_eq!(again.sha, first.sha);

    write(&at.machine, "notes.md", "two\n");
    let next = checkpoint_carried(&at.project, &request(3_000), &at.carry())
        .await
        .expect("saved");
    let second_parent = format!("{}^2", next.sha);
    assert_eq!(
        git(&fixture.origin, &["rev-parse", &second_parent]),
        first.sha,
        "chained"
    );
}

#[tokio::test]
async fn a_checkpoint_another_workspace_pushed_is_built_on() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let old = fixture.clone_as("old");
    git(&old, &["checkout", "-q", "-b", BRANCH]);
    write(&old, "a.txt", "a\n");
    commit_all(&old, "unpushed");
    let first = checkpoint(&old, &request(1_000)).await.expect("saved");

    let at = places(&fixture);
    write(&at.machine, "b.txt", "b\n");
    let second = checkpoint_carried(&at.project, &request(2_000), &at.carry())
        .await
        .expect("saved");

    assert!(second.regressed && second.attempts >= 2, "{second:?}");
    let refname = wip_ref(MEMBER, BRANCH);
    assert_eq!(git(&fixture.origin, &["rev-parse", &refname]), second.sha);
    let second_parent = format!("{}^2", second.sha);
    assert_eq!(
        git(&fixture.origin, &["rev-parse", &second_parent]),
        first.sha
    );
}

/// Make `origin` refuse a push that holds a file named `key.txt`, in the
/// words of GitHub's push protection.
#[cfg(unix)]
fn refuse_key_files(origin: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let hook = origin.join("hooks/pre-receive");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let script = "#!/bin/sh\nwhile read old new name; do\n  if git cat-file -e \"$new:key.txt\" \
                  2>/dev/null; then\n    echo 'GH013: push protection: key.txt' >&2\n    exit 1\n  \
                  fi\ndone\n";
    std::fs::write(&hook, script).unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A file that holds what looks like a GitHub token.
fn planted_key() -> String {
    format!("token = ghp_{}\n", "a1B2".repeat(9))
}

#[tokio::test]
async fn a_planted_key_in_carried_work_is_stored_but_flagged() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let at = places(&fixture);
    write(&at.machine, "key.txt", &planted_key());
    write(&at.machine, "notes.md", "nothing secret\n");
    let saved = checkpoint_carried(&at.project, &request(1_000), &at.carry())
        .await
        .expect("saved");
    assert_eq!(saved.flagged, ["key.txt"]);
    assert!(saved.skipped.is_empty(), "{saved:?}");
    assert!(files_in(&fixture.origin, &saved.sha).contains(&"key.txt".to_string()));
}

#[cfg(unix)]
#[tokio::test]
async fn an_added_file_the_remote_refuses_as_a_secret_is_left_out_and_said() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    refuse_key_files(&fixture.origin);
    let at = places(&fixture);
    write(&at.machine, "key.txt", &planted_key());
    write(&at.machine, "notes.md", "kept\n");
    let mut carried = at.carry();
    carried.left_out = vec![".env".to_string()];
    let index = std::fs::read(at.project.join(".git/index")).unwrap();

    let saved = checkpoint_carried(&at.project, &request(1_000), &carried)
        .await
        .expect("saved without the key");

    assert_eq!(saved.skipped, [".env", "key.txt"]);
    assert_eq!(saved.attempts, 2, "{saved:?}");
    assert_eq!(files_in(&fixture.origin, &saved.sha).len(), 4);
    assert!(!files_in(&fixture.origin, &saved.sha).contains(&"key.txt".to_string()));
    let message = git(&fixture.origin, &["log", "-1", "--format=%B", &saved.sha]);
    assert!(message.contains("Aura-Skipped: .env"), "{message}");
    assert!(message.contains("Aura-Skipped: key.txt"), "{message}");
    assert_eq!(
        std::fs::read(at.project.join(".git/index")).unwrap(),
        index,
        "the repository's own index is untouched"
    );
    assert_eq!(git(&at.project, &["status", "--porcelain"]), "");
}

#[tokio::test]
async fn work_that_cannot_be_saved_from_here_is_refused_with_what_it_holds() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let at = places(&fixture);
    write(&at.machine, "lib.rs", "// changed\n");
    commit_all(&at.machine, "work");
    write(&at.machine, "notes.md", "dirty\n");
    let carried = at.carry();

    let gone = "0123456789abcdef0123456789abcdef01234567";
    for bad in [
        Carried {
            head: gone.to_string(),
            ..carried.clone()
        },
        Carried {
            tree: "HEAD".to_string(),
            ..carried.clone()
        },
        Carried {
            branch: "-x".to_string(),
            ..carried.clone()
        },
    ] {
        let refused = checkpoint_carried(&at.project, &request(1_000), &bad).await;
        assert_eq!(refused.expect_err("refused").kind, FailKind::Other);
    }
    let mut other = request(1_000);
    other.member = "../x".to_string();
    assert!(checkpoint_carried(&at.project, &other, &carried)
        .await
        .is_err());

    git(&at.project, &["remote", "remove", "origin"]);
    let failed = checkpoint_carried(&at.project, &request(1_000), &carried)
        .await
        .expect_err("no origin");
    assert_eq!(failed.kind, FailKind::NoOrigin);
    assert_eq!(failed.branch.as_deref(), Some(BRANCH));
    assert_eq!(failed.head.as_deref(), Some(carried.head.as_str()));
    assert_eq!(&*failed.dirty, ["A  notes.md"]);
    assert!(failed.has_work());
}
