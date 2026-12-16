//! Local claim and credential-store prerequisites; no network.
use super::*;

#[tokio::test]
async fn recovery_needs_both_current_claim_and_matching_installed_credential() {
    let home = tempfile::tempdir().unwrap();
    let mut node = node();
    Arc::get_mut(&mut node).unwrap().home = Some(home.path().to_owned());
    let git = git_claim(Some("bxds_fixture"));
    let apply = |git| {
        let mut grant = claim(vec![]);
        grant.git = Some(git);
        node.apply_claim(grant, 8080);
    };
    apply(git.clone());
    assert!(node.recovery_origin().await.is_none());
    write_git_files(home.path(), &git).unwrap();
    assert_eq!(node.recovery_origin().await, git.remote_url);
    apply(git_claim(None));
    assert!(node.recovery_origin().await.is_none());
    apply(git_claim(Some("bxds_rotated")));
    assert!(node.recovery_origin().await.is_none());
    for remote_url in [None, Some("file:///tmp/not-a-claimed-repo".into())] {
        apply(GitClaim {
            remote_url,
            ..git.clone()
        });
        assert!(node.recovery_origin().await.is_none());
    }
}
