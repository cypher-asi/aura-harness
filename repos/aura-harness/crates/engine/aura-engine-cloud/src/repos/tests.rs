use super::*;
use crate::fake::FakeProvider;
use crate::github::FakeRepoTokens;

fn repo(name: &str) -> RepoRef {
    RepoRef {
        owner: "acme".into(),
        name: name.into(),
    }
}

fn sync() -> (RepoSync, FakeProvider, Arc<FakeRepoTokens>) {
    let fake = FakeProvider::new();
    let tokens = Arc::new(FakeRepoTokens::new("aura-agents"));
    let sync = RepoSync::new(Arc::new(fake.clone()), Some(tokens.clone()), "inst01abcdef");
    (sync, fake, tokens)
}

fn in_minutes(minutes: u64) -> u64 {
    now_ms() + minutes * 60 * 1000
}

#[tokio::test]
async fn a_repo_gets_one_secret_bound_to_github_headers() {
    let (sync, fake, tokens) = sync();
    tokens.install(&repo("app"), "ghs_one", in_minutes(60));
    let status = sync.ensure(&repo("app")).await.expect("ensure");
    assert!(status.linked);
    assert_eq!(status.error, None);
    assert!(names::is_repo_secret(&status.secret));
    assert!(
        status.secret.starts_with("AURA_GH_INST01_"),
        "{}",
        status.secret
    );
    assert_eq!(
        fake.secret_value(&status.secret).as_deref(),
        Some("ghs_one")
    );
    let secret = &fake.secrets()[&status.secret];
    assert_eq!(secret.domains, ["github.com", "api.github.com"]);
    assert_eq!(secret.replace_in, ["headers"]);
    assert!(!format!("{sync:?}{status:?}").contains("ghs_"));
}

#[tokio::test]
async fn tokens_are_reminted_only_inside_the_margin() {
    let (sync, fake, tokens) = sync();
    tokens.install(&repo("app"), "ghs_one", in_minutes(60));
    let name = sync.ensure(&repo("app")).await.expect("ensure").secret;
    sync.tick(&[repo("app")]).await;
    assert_eq!(tokens.mints(&repo("app")), 1, "an hour left: no mint");

    // Twenty minutes left: inside the 30-minute margin.
    sync.repos
        .lock()
        .get_mut(&repo("app"))
        .expect("state")
        .expires_at_ms = Some(in_minutes(20));
    tokens.install(&repo("app"), "ghs_two", in_minutes(60));
    sync.tick(&[repo("app")]).await;
    assert_eq!(tokens.mints(&repo("app")), 2);
    assert_eq!(fake.secret_value(&name).as_deref(), Some("ghs_two"));
    assert_eq!(
        fake.calls_matching("SetSecret(").len(),
        2,
        "rotation keeps the name"
    );
}

#[tokio::test]
async fn a_repo_without_the_app_holds_unlinked_with_the_install_link() {
    let (sync, fake, tokens) = sync();
    let status = sync.ensure(&repo("private")).await.expect("ensure");
    assert!(!status.linked);
    assert_eq!(fake.secret_value(&status.secret).as_deref(), Some(UNLINKED));
    assert_eq!(
        status.install_url.as_deref(),
        Some("https://github.com/apps/aura-agents/installations/new")
    );
    assert!(status.error.is_some_and(|e| e.contains("isn't installed")));

    // Backing off: the next tick doesn't ask GitHub again.
    sync.tick(&[repo("private")]).await;
    assert_eq!(tokens.mints(&repo("private")), 1);

    // Installed later: a placement (strict) picks it up at once.
    tokens.install(&repo("private"), "ghs_now", in_minutes(60));
    let status = sync.ensure(&repo("private")).await.expect("ensure");
    assert!(status.linked);
    assert_eq!(status.install_url, None);
    assert_eq!(
        fake.secret_value(&status.secret).as_deref(),
        Some("ghs_now")
    );
}

#[tokio::test]
async fn a_failing_mint_keeps_the_old_token_and_backs_off_alone() {
    let (sync, fake, tokens) = sync();
    tokens.install(&repo("a"), "ghs_a1", in_minutes(10));
    tokens.install(&repo("b"), "ghs_b1", in_minutes(10));
    let a = sync.ensure(&repo("a")).await.expect("a").secret;
    let b = sync.ensure(&repo("b")).await.expect("b").secret;
    tokens.fail(
        &repo("a"),
        GithubError::Transport {
            op: "token mint",
            message: "timed out".into(),
        },
    );
    tokens.install(&repo("b"), "ghs_b2", in_minutes(60));
    sync.tick(&[repo("a"), repo("b")]).await;
    assert_eq!(fake.secret_value(&a).as_deref(), Some("ghs_a1"), "kept");
    assert_eq!(fake.secret_value(&b).as_deref(), Some("ghs_b2"));
    assert!(sync
        .status(&repo("a"))
        .and_then(|s| s.error)
        .is_some_and(|e| e.contains("timed out")));
    sync.tick(&[repo("a")]).await;
    assert_eq!(tokens.mints(&repo("a")), 2, "backing off");
}

#[tokio::test]
async fn refresh_requires_a_pin_and_rotates_the_original_secret_across_restart() {
    let (sync, fake, tokens) = sync();
    let dir = tempfile::tempdir().expect("binding home");
    let sync = sync.with_binding_home(dir.path());
    let original = repo("app");
    let candidate = RepoRef {
        owner: "moved".into(),
        name: "renamed".into(),
    };
    tokens.install_id(&candidate, 41, "new", in_minutes(10));
    assert!(sync.refresh(&original, &candidate, None).await.is_err());
    assert_eq!(tokens.mints(&candidate), 0);

    tokens.install_id(&original, 41, "first", in_minutes(60));
    let secret = sync.ensure(&original).await.expect("initial pin").secret;
    tokens.install(&repo("other"), "wrong", in_minutes(60));
    assert!(sync.refresh(&original, &repo("other"), None).await.is_err());
    assert_eq!(fake.secret_value(&secret).as_deref(), Some("first"));
    assert_eq!(
        sync.binding(&original).await.unwrap().unwrap().canonical,
        original
    );

    assert!(
        sync.refresh(&original, &candidate, Some(7)).await.is_err(),
        "a confirmation never overrides a pin"
    );
    let binding = sync
        .refresh(&original, &candidate, None)
        .await
        .expect("refresh");
    assert_eq!(
        binding,
        RepoBinding {
            id: 41,
            canonical: candidate.clone(),
            aliases: vec![original.clone()],
        }
    );
    assert_eq!(fake.secret_value(&secret).as_deref(), Some("new"));
    drop(sync);
    let sync = RepoSync::new(Arc::new(fake.clone()), Some(tokens.clone()), "inst01abcdef")
        .with_binding_home(dir.path());
    assert_eq!(sync.binding(&original).await.unwrap(), Some(binding));
    assert_eq!(sync.binding(&candidate).await.unwrap(), None);
    tokens.install_id(&original, 91, "recycled", in_minutes(60));
    tokens.install(&candidate, "rotated", in_minutes(10));
    sync.tick(std::slice::from_ref(&original)).await;
    assert_eq!(fake.secret_value(&secret).as_deref(), Some("rotated"));
    tokens.install_id(&candidate, 92, "also-recycled", in_minutes(60));
    sync.tick(&[original]).await;
    assert_eq!(fake.secret_value(&secret).as_deref(), Some(UNLINKED));
    assert_eq!(fake.secrets().len(), 1);
}

#[tokio::test]
async fn without_an_app_every_repo_holds_unlinked() {
    let fake = FakeProvider::new();
    let sync = RepoSync::new(Arc::new(fake.clone()), None, "inst01");
    assert!(!sync.configured());
    let status = sync.ensure(&repo("app")).await.expect("ensure");
    assert!(!status.linked);
    assert!(status
        .error
        .is_some_and(|e| e.contains("AURA_GITHUB_APP_ID")));
    assert_eq!(fake.secret_value(&status.secret).as_deref(), Some(UNLINKED));
    assert_eq!(sync.identity().await, None);
}

/// A binding from before pins (the #zpay case): the old name no longer
/// mints, and only an ID the user confirmed can establish the pin. A
/// confirmation naming another repository's ID is refused.
#[tokio::test]
async fn an_unpinned_rename_needs_the_confirmed_id_of_the_same_repository() {
    let (sync, fake, tokens) = sync();
    let original = repo("z-billing");
    let renamed = repo("zpay");
    tokens.install_id(&renamed, 1_147_726_526, "renamed", in_minutes(60));
    assert!(sync.refresh(&original, &renamed, None).await.is_err());
    assert!(sync.refresh(&original, &renamed, Some(5)).await.is_err());
    assert_eq!(
        sync.binding(&original).await.unwrap(),
        None,
        "nothing pinned"
    );
    let binding = sync
        .refresh(&original, &renamed, Some(1_147_726_526))
        .await
        .expect("confirmed");
    assert_eq!(binding.canonical, renamed);
    assert_eq!(binding.known_names(&original), [original.clone(), renamed]);
    let secret = sync.secret_name(&original);
    assert_eq!(fake.secret_value(&secret).as_deref(), Some("renamed"));
}
