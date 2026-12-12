//! The read-only twin of a [`RepoSync`].

use super::*;
use crate::fake::FakeProvider;
use crate::github::FakeRepoTokens;

fn repo() -> RepoRef {
    RepoRef::from_full_name("acme/app").expect("repo")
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
async fn a_reader_keeps_a_read_token_in_its_own_secret() {
    let (sync, fake, tokens) = sync();
    tokens.install(&repo(), "ghs_one", in_minutes(60));
    let reader = sync.reader();
    assert!(Arc::ptr_eq(&reader, &sync.reader()), "made once");
    assert_eq!(reader.access(), RepoAccess::Read);

    let status = reader.ensure(&repo()).await.expect("ensure");
    assert!(status.linked);
    assert!(
        status.secret.starts_with("AURA_GHR_INST01_"),
        "{}",
        status.secret
    );
    assert!(names::is_repo_secret(&status.secret));
    assert_eq!(
        status.secret,
        names::repo_read_secret("inst01abcdef", "acme/app")
    );
    assert_eq!(
        fake.secret_value(&status.secret).as_deref(),
        Some("read:ghs_one")
    );
    let secret = &fake.secrets()[&status.secret];
    assert_eq!(secret.domains, ["github.com", "api.github.com"]);
    assert_eq!(secret.replace_in, ["headers"]);
    assert_eq!(tokens.read_mints(&repo()), 1);
    assert_eq!(tokens.mints(&repo()), 0, "never a write token");

    // The writer is untouched: no secret, no state, no mint.
    let write = sync.secret_name(&repo());
    assert_ne!(write, status.secret);
    assert_eq!(fake.secret_value(&write), None);
    assert!(sync.synced().is_empty());
    assert_eq!(reader.synced(), [repo()]);
    assert_eq!(fake.secrets().len(), 1);
}

#[tokio::test]
async fn a_reader_mints_under_its_writers_pin() {
    let (sync, fake, tokens) = sync();
    let dir = tempfile::tempdir().expect("binding home");
    let sync = sync.with_binding_home(dir.path());
    tokens.install_id(&repo(), 41, "ghs_one", in_minutes(60));
    let write = sync.ensure(&repo()).await.expect("writer pins").secret;
    let reader = sync.reader();
    let read = reader.ensure(&repo()).await.expect("reader").secret;
    assert_eq!(
        reader.binding(&repo()).await.expect("pin").map(|b| b.id),
        Some(41)
    );
    assert_eq!(fake.secret_value(&write).as_deref(), Some("ghs_one"));
    assert_eq!(fake.secret_value(&read).as_deref(), Some("read:ghs_one"));

    // Another repository at the pinned name: the reader refuses it too.
    tokens.install_id(&repo(), 99, "ghs_other", in_minutes(60));
    reader
        .repos
        .lock()
        .get_mut(&repo())
        .expect("state")
        .expires_at_ms = Some(in_minutes(5));
    reader.tick(&reader.synced()).await;
    assert_eq!(fake.secret_value(&read).as_deref(), Some(UNLINKED));
    assert_eq!(tokens.read_mints(&repo()), 2);
}

/// The merge queue runner's twin mints with the land call alone, under
/// its writer's pin, into its own `AURA_GHQ_` secret.
#[tokio::test]
async fn a_lander_keeps_the_runners_token_in_its_own_secret() {
    let (sync, fake, tokens) = sync();
    let dir = tempfile::tempdir().expect("binding home");
    let sync = sync.with_binding_home(dir.path());
    tokens.install_id(&repo(), 41, "ghs_one", in_minutes(60));
    let lander = sync.lander();
    assert!(Arc::ptr_eq(&lander, &sync.lander()), "made once");
    assert!(!Arc::ptr_eq(&lander, &sync.reader()));
    assert_eq!(lander.access(), RepoAccess::Land);

    let status = lander.ensure(&repo()).await.expect("ensure");
    assert!(status.linked);
    assert!(
        status.secret.starts_with("AURA_GHQ_INST01_"),
        "{}",
        status.secret
    );
    assert!(names::is_repo_secret(&status.secret));
    assert_eq!(
        status.secret,
        names::repo_land_secret("inst01abcdef", "acme/app")
    );
    assert_eq!(
        fake.secret_value(&status.secret).as_deref(),
        Some("land:ghs_one")
    );
    assert_eq!(tokens.land_mints(&repo()), 1);
    assert_eq!(tokens.mints(&repo()), 0, "never a member's token");
    assert_eq!(tokens.read_mints(&repo()), 0);
    assert!(sync.synced().is_empty());
    assert_eq!(lander.synced(), [repo()]);

    // The writer mints under the pin the lander made.
    let write = sync.ensure(&repo()).await.expect("writer").secret;
    assert_eq!(fake.secret_value(&write).as_deref(), Some("ghs_one"));
    assert_eq!(
        sync.binding(&repo()).await.expect("pin").map(|b| b.id),
        Some(41)
    );
}

/// With an App of its own, the runner's twin mints only with that App,
/// and the members' sync and its reader only with the members' App: GitHub
/// sees two bots, and a ruleset can let only the runner's through.
#[tokio::test]
async fn with_its_own_app_the_runner_mints_apart_from_the_members() {
    let (sync, fake, members) = sync();
    let runner = Arc::new(FakeRepoTokens::new("aura-merge-queue"));
    let sync = sync.with_land_tokens(Some(runner.clone()));
    assert!(sync.runner_has_own_app());
    members.install_id(&repo(), 41, "ghs_member", in_minutes(60));
    runner.install_id(&repo(), 41, "ghs_runner", in_minutes(60));

    let write = sync.ensure(&repo()).await.expect("writer").secret;
    let read = sync.reader().ensure(&repo()).await.expect("reader").secret;
    let land = sync.lander().ensure(&repo()).await.expect("lander").secret;
    assert_eq!(fake.secret_value(&write).as_deref(), Some("ghs_member"));
    assert_eq!(fake.secret_value(&land).as_deref(), Some("land:ghs_runner"));
    assert!(fake.secret_value(&read).is_some());
    assert_eq!(runner.land_mints(&repo()), 1);
    assert_eq!(runner.mints(&repo()) + runner.read_mints(&repo()), 0);
    assert_eq!(
        members.land_mints(&repo()),
        0,
        "no member token has workflows"
    );
    assert_eq!(
        (members.mints(&repo()), members.read_mints(&repo())),
        (1, 1)
    );
    let bot = sync.lander().identity().await.expect("the runner's bot");
    assert_eq!(bot.slug, "aura-merge-queue");
    let bot = sync.identity().await.expect("the members' bot");
    assert_eq!(bot.slug, "aura-agents");
}

/// Without an App of its own the runner mints with the members' App, as
/// before: it keeps landing, but a ruleset can't tell it apart.
#[tokio::test]
async fn without_its_own_app_the_runner_mints_with_the_members_app() {
    let (sync, _, members) = sync();
    assert!(!sync.runner_has_own_app());
    members.install(&repo(), "ghs_one", in_minutes(60));
    assert!(sync.lander().ensure(&repo()).await.expect("lander").linked);
    assert_eq!(members.land_mints(&repo()), 1);
}
