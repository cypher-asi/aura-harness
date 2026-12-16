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

fn hub_with(tokens: Arc<crate::github::FakeRepoTokens>) -> (Arc<CloudHub>, tempfile::TempDir) {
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
    assert!(!hub.has_env_github_app());
    hub.set_repo_tokens(Some(tokens));
    (hub, dir)
}

/// One App: the runner's secret holds the land token (`mint_land`), the
/// members' secret a member's, both minted with the tokens the hub was
/// given.
#[tokio::test]
async fn the_runner_gets_the_land_token_in_its_own_secret() {
    use crate::github::FakeRepoTokens;
    let repo = RepoRef::from_full_name("acme/app").expect("repo");
    let tokens = Arc::new(FakeRepoTokens::new("cypher-asi-aura"));
    tokens.install_id(&repo, 7, "ghs_one", u64::MAX);
    let (hub, _dir) = hub_with(tokens.clone());
    let secrets = hub.runner_secrets(&repo).await.expect("secrets");
    assert!(secrets.land.starts_with("AURA_GHQ_"), "{secrets:?}");
    assert!(secrets.members.starts_with("AURA_GH_"), "{secrets:?}");
    assert_eq!(tokens.land_mints(&repo), 1);
    assert_eq!(tokens.mints(&repo), 1);
}
