use super::*;
use std::sync::Arc;

#[tokio::test(start_paused = true)]
async fn a_start_that_never_ends_fails_as_a_timeout() {
    let hung = std::future::pending::<CloudResult<()>>();
    let ended = within(START_TIMEOUT, "queue runner start", hung).await;
    assert!(
        matches!(ended, Err(CloudError::Timeout { op: "queue runner start", after }) if after == START_TIMEOUT),
        "{ended:?}"
    );
    let quick = within(START_TIMEOUT, "queue runner start", async { Ok(7) }).await;
    assert_eq!(quick.ok(), Some(7));
}

#[test]
fn a_machine_with_an_engine_installs_none() {
    assert!(ENGINE_SCRIPT.starts_with(
        "set -e; if command -v docker >/dev/null 2>&1 || command -v podman >/dev/null 2>&1; then exit 0; fi;"
    ));
    assert!(ENGINE_SCRIPT.contains("docker.io"));
}

#[test]
fn the_runner_clone_is_fetched_when_it_is_there() {
    let script = clone_script(
        "https://github.com/o/r.git",
        "/home/boxd/aura-queue/ab/repo",
        "master",
    )
    .unwrap();
    assert!(script.ends_with("cd '/home/boxd/aura-queue/ab/repo'; git config aura.target 'master'"));
    assert!(script.contains("if [ -d '/home/boxd/aura-queue/ab/repo/.git' ]"));
    assert!(script.contains("fetch --prune origin"));
    assert!(
        script.contains("git clone 'https://github.com/o/r.git' '/home/boxd/aura-queue/ab/repo'")
    );
}

fn secrets() -> land::RunnerSecrets {
    land::RunnerSecrets {
        land: "AURA_GHQ_INST01_0A1B2C3D".into(),
        members: "AURA_GH_INST01_0A1B2C3D".into(),
    }
}

/// A claim that refuses the names in `refused` as an older node does,
/// recording every name it was asked with.
fn claim<'a>(
    refused: &'a [&'a str],
    asked: &'a parking_lot::Mutex<Vec<String>>,
) -> impl FnMut(String) -> std::future::Ready<CloudResult<String>> + 'a {
    move |secret: String| {
        asked.lock().push(secret.clone());
        std::future::ready(if refused.contains(&secret.as_str()) {
            Err(CloudError::InvalidResponse {
                op: "claim",
                message: format!("{secret} which is not a repository secret"),
            })
        } else {
            Ok(secret)
        })
    }
}

#[tokio::test]
async fn the_runner_is_claimed_with_its_own_secret() {
    let asked = parking_lot::Mutex::new(Vec::new());
    let claimed = land::claim_with_fallback(&secrets(), claim(&[], &asked)).await;
    assert_eq!(claimed.ok(), Some(secrets().land));
    assert_eq!(*asked.lock(), [secrets().land], "claimed once");
    assert_eq!(secrets().both(), [secrets().land, secrets().members]);
}

#[tokio::test]
async fn an_older_runner_node_is_claimed_again_with_the_members_secret() {
    let asked = parking_lot::Mutex::new(Vec::new());
    let refused = [secrets().land];
    let refused = [refused[0].as_str()];
    let claimed = land::claim_with_fallback(&secrets(), claim(&refused, &asked)).await;
    assert_eq!(claimed.ok(), Some(secrets().members));
    assert_eq!(*asked.lock(), [secrets().land, secrets().members]);
}

#[tokio::test]
async fn when_both_claims_fail_the_first_error_is_returned() {
    let asked = parking_lot::Mutex::new(Vec::new());
    let both = secrets();
    let refused = [both.land.as_str(), both.members.as_str()];
    let claimed = land::claim_with_fallback(&both, claim(&refused, &asked)).await;
    let Err(CloudError::InvalidResponse { message, .. }) = claimed else {
        panic!("not the claim's error: {claimed:?}");
    };
    assert!(message.starts_with(&both.land), "{message}");
    assert_eq!(asked.lock().len(), 2, "claimed once more, then no more");
}

fn hub_with(
    members: Arc<crate::github::FakeRepoTokens>,
    runner: Option<Arc<crate::github::FakeRepoTokens>>,
) -> (Arc<CloudHub>, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let store: Arc<dyn aura_store_db::Store> =
        Arc::new(aura_store_db::RocksStore::open(dir.path().join("db"), false).expect("open"));
    let hub = CloudHub::new(
        aura_config::CloudConfig::defaults(),
        store,
        dir.path().join("cloud"),
        Arc::new(crate::FakeProvider::new()),
        crate::snapshots::AuraBinary::Installed,
    )
    .expect("hub");
    hub.set_repo_tokens(Some(members));
    hub.set_runner_tokens(runner.map(|runner| runner as Arc<dyn crate::github::RepoTokens>));
    (hub, dir)
}

/// The runner's secret and git identity come from its own App; the
/// members' secret, which agents get, from theirs.
#[tokio::test]
async fn the_runner_gets_its_own_apps_token_and_bot() {
    use crate::github::FakeRepoTokens;
    let repo = RepoRef::from_full_name("acme/app").expect("repo");
    let (members, runner) = (
        Arc::new(FakeRepoTokens::new("aura-agents")),
        Arc::new(FakeRepoTokens::new("aura-merge-queue")),
    );
    members.install_id(&repo, 7, "ghs_member", u64::MAX);
    runner.install_id(&repo, 7, "ghs_runner", u64::MAX);
    let (hub, _dir) = hub_with(members.clone(), Some(runner.clone()));
    let secrets = hub.runner_secrets(&repo).await.expect("secrets");
    assert!(secrets.land.starts_with("AURA_GHQ_"), "{secrets:?}");
    assert_eq!(runner.land_mints(&repo), 1);
    assert_eq!(members.land_mints(&repo), 0);
    let bot = hub.runner_identity().await.expect("bot");
    assert_eq!(bot.slug, "aura-merge-queue");
}

/// The runner's own App not installed on the repository stops its start
/// with the App's install link; it never lands as the members' App.
#[tokio::test]
async fn a_runner_app_not_installed_stops_the_start_with_its_install_link() {
    use crate::github::FakeRepoTokens;
    let repo = RepoRef::from_full_name("acme/app").expect("repo");
    let members = Arc::new(FakeRepoTokens::new("aura-agents"));
    members.install_id(&repo, 7, "ghs_member", u64::MAX);
    let runner = Arc::new(FakeRepoTokens::new("aura-merge-queue"));
    let (hub, _dir) = hub_with(members.clone(), Some(runner));
    let err = hub.runner_secrets(&repo).await.expect_err("not installed");
    let said = err.to_string();
    assert!(said.contains("AURA_GITHUB_RUNNER_APP_ID"), "{said}");
    assert!(
        said.contains("apps/aura-merge-queue/installations/new"),
        "{said}"
    );
    assert_eq!(
        members.land_mints(&repo),
        0,
        "no fallback to the members' App"
    );
}
