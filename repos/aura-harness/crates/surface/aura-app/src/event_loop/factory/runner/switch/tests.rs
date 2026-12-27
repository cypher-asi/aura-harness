use super::*;

#[tokio::test]
async fn forbidden_stage_leaves_cloud_requested_but_local_effective_on_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (_, repo) = super::super::tests::hook_in(dir.path());
    save_preference(&repo, true).await.unwrap();
    let mut view = Placement {
        cloud: true,
        effective: "local".into(),
        handoff: String::new(),
    };
    let line = view
        .finish(&repo, Err("stage HTTP 403".into()))
        .await
        .unwrap_err();
    assert!(line.contains("stage HTTP 403"));
    view.cloud = saved_cloud(&repo).await.unwrap();
    view.handoff.clear();
    assert_eq!(view.line(), "Merges still run locally. Waiting for Cloud.");
}

#[tokio::test]
async fn git_alone_never_confirms_or_persists_a_switch() {
    let dir = tempfile::tempdir().unwrap();
    let (hook, repo) = super::super::tests::hook_in(dir.path());
    let owner = "runner:aura-queue-1234abcd-4321aaaa";
    let seen = Ok(LeaseSeen::Live {
        owner: owner.into(),
        until: chrono::DateTime::<chrono::Utc>::MAX_UTC,
    });
    let mut view = Placement {
        cloud: true,
        effective: hook.effective(&seen),
        handoff: String::new(),
    };
    assert!(hook.link.read().await.is_none());
    assert!(view.line().contains(owner));
    assert!(view.line().contains("Waiting for"));
    save_preference(&repo, false).await.unwrap();
    let line = view
        .finish(
            &repo,
            Err("Git lease transferred; readiness unconfirmed".into()),
        )
        .await
        .unwrap_err();
    assert_eq!(view.line(), line);
    assert!(line.contains("readiness unconfirmed"));
    assert_eq!(saved_cloud(&repo).await, Some(false));
}

#[tokio::test]
async fn failed_restart_preference_does_not_reclassify_a_verified_transfer() {
    let dir = tempfile::tempdir().unwrap();
    let (_, repo) = super::super::tests::hook_in(dir.path());
    let mut view = Placement {
        cloud: true,
        effective: "cloud (runner:verified)".into(),
        handoff: String::new(),
    };
    save_preference(&repo, false).await.unwrap();
    let blocked = repo
        .queue_dir()
        .join(PREFERENCE)
        .with_extension("placement.tmp");
    tokio::fs::create_dir(&blocked).await.unwrap();
    let warning = view.finish(&repo, Ok(())).await.unwrap();
    assert!(warning.contains("Cloud runner connected."));
    assert!(warning.contains("Could not save this choice for restart"));
    assert!(!warning.contains("transfer"));
    assert_eq!(view.line(), warning);
    assert_eq!(saved_cloud(&repo).await, Some(false));
    tokio::fs::remove_dir(blocked).await.unwrap();
    let success = view.finish(&repo, Ok(())).await.unwrap();
    assert_eq!(success, "Cloud runner connected.");
    assert_eq!(saved_cloud(&repo).await, Some(true));
}
