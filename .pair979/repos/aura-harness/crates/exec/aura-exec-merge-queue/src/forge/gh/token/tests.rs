#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::super::RepoSlug;
use super::*;
use std::path::{Path, PathBuf};

/// A `gh` whose `auth token` prints the token in `dir/token`, and fails
/// the way gh does when that file is gone.
fn signed_in_gh(dir: &Path) -> PathBuf {
    let script = dir.join("gh-auth");
    let token = dir.join("token");
    aura_core_types::test_support::write_executable(
        &script,
        &format!(
            "#!/bin/sh\n[ \"$1 $2\" = 'auth token' ] || exit 2\n\
             cat '{}' 2>/dev/null || {{ echo 'no oauth token found for github.com' >&2; exit 1; }}\n",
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

#[tokio::test]
async fn git_gets_the_token_gh_signed_in_with_and_keeps_it_when_gh_stops_answering() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("token"), "gho_fromGh\n").unwrap();
    let forge = signed_in_forge(dir.path());
    assert_eq!(forge.url(), "https://github.com");
    assert_eq!(forge.git_token().await, GitToken::new("gho_fromGh"));

    // The keyring stops answering: the last token is used again.
    std::fs::remove_file(dir.path().join("token")).unwrap();
    let clone = forge.clone();
    assert_eq!(clone.git_token().await, GitToken::new("gho_fromGh"));
    assert!(!format!("{forge:?}").contains("gho_fromGh"));

    // Never signed in: no token, and git is left to its own config.
    let fresh = signed_in_forge(dir.path());
    assert_eq!(fresh.git_token().await, None);
}

#[tokio::test]
async fn git_gets_the_fixed_token_then_the_environment_before_gh() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("token"), "gho_fromGh").unwrap();
    let fixed = signed_in_forge(dir.path()).with_token(Some("fixed".to_string()));
    assert_eq!(fixed.git_token().await, GitToken::new("fixed"));

    let mut from_env = signed_in_forge(dir.path());
    from_env.env = |name| (name == "GITHUB_TOKEN").then(|| "ghs_env".to_string());
    assert_eq!(from_env.git_token().await, GitToken::new("ghs_env"));

    let mut both = signed_in_forge(dir.path());
    both.env = |name| Some(format!("{name}_value"));
    assert_eq!(both.git_token().await, GitToken::new("GH_TOKEN_value"));
}
