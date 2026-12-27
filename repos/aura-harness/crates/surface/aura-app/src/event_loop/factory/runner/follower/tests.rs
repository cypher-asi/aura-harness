use super::*;

#[tokio::test]
async fn a_granted_lease_uses_clean_https_and_refuses_a_changed_origin() {
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        assert!(std::process::Command::new("git")
            .current_dir(dir.path())
            .args(args)
            .status()
            .unwrap()
            .success());
    };
    git(&["init", "-q"]);
    let url = "git@github.com:example/one.git";
    git(&["remote", "add", "origin", url]);
    let reader = LeaseReader {
        top: dir.path().into(),
        slug: RepoSlug::from_remote_url(url).unwrap(),
    };
    assert_eq!(reader.remote(), "https://github.com/example/one.git");
    assert_eq!(reader.current_repo().await.unwrap().name, "one");
    git(&[
        "remote",
        "set-url",
        "origin",
        "https://github.com/example/two",
    ]);
    assert!(reader.current_repo().await.is_none());
}
