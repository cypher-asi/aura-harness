#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::super::RepoSlug;
use super::*;
use std::path::{Path, PathBuf};

/// A `gh` whose `auth token` prints the token in `dir/token`, and fails
/// the way gh does when that file is gone. Each run adds a line to
/// `dir/runs`.
fn signed_in_gh(dir: &Path) -> PathBuf {
    let script = dir.join("gh-auth");
    let token = dir.join("token");
    aura_core_types::test_support::write_executable(
        &script,
        &format!(
            "#!/bin/sh\n[ \"$1 $2\" = 'auth token' ] || exit 2\necho run >> '{}'\n\
             cat '{}' 2>/dev/null || {{ echo 'no oauth token found for github.com' >&2; exit 1; }}\n",
            dir.join("runs").display(),
            token.display()
        ),
    )
    .unwrap();
    script
}

fn signed_in_forge(dir: &Path) -> GhForge {
    let mut forge = GhForge::new(RepoSlug::from_remote_url("git@github.com:o/r").unwrap())
        .with_program(signed_in_gh(dir));
    forge.env = |_| None;
    forge
}

/// How many times the `gh` of `dir` ran.
fn runs(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("runs")).map_or(0, |runs| runs.lines().count())
}

fn sign_in(dir: &Path, token: &str) {
    std::fs::write(dir.join("token"), format!("{token}\n")).unwrap();
}

#[tokio::test]
async fn git_gets_the_token_gh_signed_in_with_and_keeps_it_when_gh_stops_answering() {
    let dir = tempfile::tempdir().unwrap();
    sign_in(dir.path(), "gho_fromGh");
    let forge = signed_in_forge(dir.path());
    assert_eq!(forge.url(), "https://github.com");
    assert_eq!(forge.git_token().await, GitToken::new("gho_fromGh"));

    // The keyring stops answering: the last token is used again.
    std::fs::remove_file(dir.path().join("token")).unwrap();
    let clone = forge.clone();
    clone.kept().age(FRESH_FOR);
    assert_eq!(clone.git_token().await, GitToken::new("gho_fromGh"));
    assert_eq!(runs(dir.path()), 2, "gh was asked again and had none");
    assert!(!format!("{forge:?}").contains("gho_fromGh"));

    // Never signed in: no token, and git is left to its own config.
    let fresh = signed_in_forge(dir.path());
    assert_eq!(fresh.git_token().await, None);
}

#[tokio::test]
async fn gh_runs_once_for_many_git_calls_and_again_when_the_token_is_old() {
    let dir = tempfile::tempdir().unwrap();
    sign_in(dir.path(), "gho_first");
    let forge = signed_in_forge(dir.path());
    for _ in 0..5 {
        assert_eq!(forge.clone().git_token().await, GitToken::new("gho_first"));
    }
    assert_eq!(runs(dir.path()), 1);

    // Signed in anew: the kept token is used until it is old.
    sign_in(dir.path(), "gho_second");
    forge.kept().age(FRESH_FOR - Duration::from_secs(1));
    assert_eq!(forge.git_token().await, GitToken::new("gho_first"));
    forge.kept().age(Duration::from_secs(1));
    assert_eq!(forge.git_token().await, GitToken::new("gho_second"));
    assert_eq!(runs(dir.path()), 2);
}

#[tokio::test]
async fn a_refused_token_is_looked_up_again_after_a_new_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    sign_in(dir.path(), "gho_revoked");
    let forge = signed_in_forge(dir.path());
    let revoked = forge.git_token().await.unwrap();

    // Refused before the new sign-in: gh isn't asked on every call.
    forge.token_refused(&revoked);
    assert_eq!(forge.git_token().await, Some(revoked.clone()));
    assert_eq!(runs(dir.path()), 1);

    sign_in(dir.path(), "gho_new");
    forge.kept().age(RETRY_AFTER);
    assert_eq!(forge.git_token().await, GitToken::new("gho_new"));
    assert_eq!(runs(dir.path()), 2);

    // A refusal of a token it no longer keeps changes nothing.
    forge.token_refused(&revoked);
    forge.kept().age(RETRY_AFTER);
    assert_eq!(forge.git_token().await, GitToken::new("gho_new"));
    assert_eq!(runs(dir.path()), 2);
}

#[tokio::test]
async fn a_signed_out_gh_is_asked_again_only_after_a_while() {
    let dir = tempfile::tempdir().unwrap();
    let forge = signed_in_forge(dir.path());
    for _ in 0..5 {
        assert_eq!(forge.git_token().await, None);
    }
    assert_eq!(runs(dir.path()), 1);

    sign_in(dir.path(), "gho_late");
    assert_eq!(forge.git_token().await, None);
    forge.kept().age(RETRY_AFTER);
    assert_eq!(forge.git_token().await, GitToken::new("gho_late"));
    assert_eq!(runs(dir.path()), 2);
}

#[tokio::test]
async fn git_gets_the_fixed_token_then_the_environment_before_gh() {
    let dir = tempfile::tempdir().unwrap();
    sign_in(dir.path(), "gho_fromGh");
    let fixed = signed_in_forge(dir.path()).with_token(Some("fixed".to_string()));
    assert_eq!(fixed.git_token().await, GitToken::new("fixed"));

    let mut from_env = signed_in_forge(dir.path());
    from_env.env = |name| (name == "GITHUB_TOKEN").then(|| "ghs_env".to_string());
    assert_eq!(from_env.git_token().await, GitToken::new("ghs_env"));

    let mut both = signed_in_forge(dir.path());
    both.env = |name| Some(format!("{name}_value"));
    assert_eq!(both.git_token().await, GitToken::new("GH_TOKEN_value"));
    assert_eq!(runs(dir.path()), 0, "a named token takes no gh");
}
