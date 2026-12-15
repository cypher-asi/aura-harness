//! What a checkpoint holds: ignored files never, untracked files past the
//! size limit skipped and recorded, a planted key flagged (acceptance 4).

use super::*;

#[tokio::test]
async fn ignored_files_are_never_checkpointed_and_the_index_is_left_alone() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let repo = fixture.clone_as("a");
    write(&repo, "target/debug/app.bin", "binary");
    write(&repo, "build.log", "log");
    write(&repo, "notes.md", "my notes\n");
    write(&repo, "README.md", "hello, changed\n");
    let before = git(&repo, &["status", "--porcelain"]);

    let saved = checkpoint(&repo, &request(1_000)).await.expect("saved");

    let files = files_in(&fixture.origin, &saved.sha);
    assert!(files.contains(&"notes.md".to_string()), "{files:?}");
    assert!(
        !files
            .iter()
            .any(|f| f.starts_with("target/") || f.ends_with(".log")),
        "{files:?}"
    );
    let readme = git(
        &fixture.origin,
        &["show", &format!("{}:README.md", saved.sha)],
    );
    assert_eq!(readme, "hello, changed");
    assert_eq!(
        git(&repo, &["status", "--porcelain"]),
        before,
        "the index is untouched"
    );
    assert_eq!(saved.dirty.len(), 2, "{:?}", saved.dirty);
    assert!(
        saved.skipped.is_empty() && saved.flagged.is_empty(),
        "{saved:?}"
    );
}

#[tokio::test]
async fn past_the_size_limit_large_untracked_files_are_skipped_and_commits_kept() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let repo = fixture.clone_as("a");
    git(&repo, &["checkout", "-q", "-b", "work"]);
    write(&repo, "committed.bin", &"c".repeat(4_000));
    commit_all(&repo, "a big commit");
    write(&repo, "huge.dat", &"h".repeat(5_000));
    write(&repo, "small.txt", "small\n");
    let mut asked = request(1_000);
    asked.max_bytes = 1_000;

    let saved = checkpoint(&repo, &asked).await.expect("saved");

    assert_eq!(saved.skipped, ["huge.dat"]);
    let files = files_in(&fixture.origin, &saved.sha);
    assert!(files.contains(&"committed.bin".to_string()), "{files:?}");
    assert!(files.contains(&"small.txt".to_string()), "{files:?}");
    assert!(!files.contains(&"huge.dat".to_string()), "{files:?}");
    let message = git(&fixture.origin, &["log", "-1", "--format=%B", &saved.sha]);
    assert!(message.contains("Aura-Skipped: huge.dat"), "{message}");
}

/// A private key, made at run time so no scanner flags this source.
fn fake_key() -> String {
    let kind = "RSA";
    format!("-----BEGIN {kind} PRIVATE KEY-----\nMIIBOgIBAAJBAKj34GkxFhD90vcNLYLInFEX6Ppy1tPf9Cnzj4p4WGeKLs1Pt8Qu\n-----END {kind} PRIVATE KEY-----\n")
}

#[tokio::test]
async fn a_planted_key_is_stored_but_flagged() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let repo = fixture.clone_as("a");
    write(&repo, "keys/deploy.pem", &fake_key());
    write(&repo, "notes.md", "nothing secret\n");

    let saved = checkpoint(&repo, &request(1_000)).await.expect("saved");

    assert_eq!(saved.flagged, ["keys/deploy.pem"]);
    assert!(files_in(&fixture.origin, &saved.sha).contains(&"keys/deploy.pem".to_string()));
    let message = git(&fixture.origin, &["log", "-1", "--format=%B", &saved.sha]);
    assert!(
        message.contains("Aura-Flagged: keys/deploy.pem"),
        "{message}"
    );
    assert!(
        !message.contains("PRIVATE KEY"),
        "no contents in the message: {message}"
    );
}

#[test]
fn strong_token_formats_look_secret_and_prose_does_not() {
    let aws = format!("key = {}{}", "AKIA", "ABCDEFGHIJKLMNOP");
    let github = format!("{}_{}", "ghp", "a".repeat(36));
    let api_key = format!("API_KEY=\"{}-{}\"", "sk", "b".repeat(40));
    for text in [
        aws.as_str(),
        github.as_str(),
        api_key.as_str(),
        fake_key().as_str(),
    ] {
        assert!(scan::looks_secret(text), "{text}");
    }
    for text in [
        "password = hunter2",
        "sk-short",
        "the token is in the vault",
        "| #506 | 12-04 16:03 | task-todos-not-updating-when-completed-2 | stale base |",
    ] {
        assert!(!scan::looks_secret(text), "{text}");
    }
}
