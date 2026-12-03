//! The snapshot tests' git project, made with the crate's hermetic test
//! git ([`crate::test_git`]) so the machine's git config can't change it.

pub(super) use crate::test_git::git;

/// A one-commit Cargo project on `main`, with its identity in the repo's
/// own config so the code under test can commit there too.
pub(super) fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["config", "user.email", "t@t"]);
    git(dir.path(), &["config", "user.name", "t"]);
    git(dir.path(), &["config", "commit.gpgsign", "false"]);
    std::fs::write(dir.path().join("Cargo.toml"), "[package]\nname='x'\n").expect("write");
    std::fs::write(dir.path().join("Cargo.lock"), "v1").expect("write");
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "init"]);
    dir
}
