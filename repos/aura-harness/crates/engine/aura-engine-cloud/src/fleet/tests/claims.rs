use super::*;

#[tokio::test]
async fn a_machine_lists_one_repo_secret_and_its_claim_names_the_branch() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    let claims = Arc::new(Mutex::new(Vec::<NodeClaim>::new()));
    let seen = Arc::clone(&claims);
    fake.on_exec(Arc::new(move |_, _, stdin| {
        let Some(claim) = stdin.and_then(|s| serde_json::from_slice::<NodeClaim>(s).ok()) else {
            return crate::provider::ExecOutput::default();
        };
        let answer = claimed(&claim, NODE_PROTOCOL);
        seen.lock().push(claim);
        answer
    }));
    let plan = crate::names::plan_secret(ALICE, "inst-1", aura_core_auth::ProviderKind::Claude)
        .expect("name");
    let repo = crate::names::repo_secret("inst-1", "acme/app");
    for name in [&plan, &repo] {
        fake.set_secret(&crate::provider::HostSecret {
            name: name.clone(),
            value: zeroize::Zeroizing::new("unlinked".into()),
            domains: vec!["github.com".into()],
            replace_in: vec!["headers".into()],
        })
        .await
        .expect("secret");
    }
    let mut aa = request("aa", MachineOrigin::Fresh);
    aa.secrets = vec![plan.clone()];
    aa.repo_secret = Some(repo.clone());
    aa.git = Some(GitClaim {
        branch: "aura/reviewer-re36".into(),
        remote_url: Some("https://github.com/acme/app.git".into()),
        env: Some(repo.clone()),
        placeholder: None,
        author_name: Some("aura-agents[bot]".into()),
        author_email: None,
        credit: None,
    });
    fleet.provision(aa).await.expect("provision");
    assert_eq!(
        fake.machine_secrets("aura-re36-aa"),
        vec![plan, repo.clone()]
    );
    let git = claims.lock()[0].git.clone().expect("git claim");
    assert_eq!(git.branch, "aura/reviewer-re36");
    assert_eq!(git.env.as_deref(), Some(repo.as_str()));
}

/// Two machines of one owner's project share no mesh token: nodes take
/// mail only from the hub (`docs/cloud-isolation.md` I5).
#[tokio::test]
async fn machines_of_one_project_share_no_mesh_token() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    let claims = Arc::new(Mutex::new(Vec::<NodeClaim>::new()));
    let seen = Arc::clone(&claims);
    fake.on_exec(Arc::new(move |_, _, stdin| {
        let Some(claim) = stdin.and_then(|s| serde_json::from_slice::<NodeClaim>(s).ok()) else {
            return crate::provider::ExecOutput::default();
        };
        let answer = claimed(&claim, NODE_PROTOCOL);
        seen.lock().push(claim);
        answer
    }));
    for agent in ["aa", "bb"] {
        fleet
            .provision(request(agent, MachineOrigin::Fresh))
            .await
            .expect("provision");
    }
    let claims = claims.lock();
    assert_eq!(claims.len(), 2);
    assert_ne!(claims[0].mesh_token, claims[1].mesh_token);
}

#[tokio::test]
async fn a_plan_secret_passed_as_the_repository_secret_is_refused() {
    let (fleet, _, _) = fleet(Duration::from_secs(300));
    let mut bb = request("bb", MachineOrigin::Fresh);
    bb.repo_secret = Some(
        crate::names::plan_secret(BOB, "inst-1", aura_core_auth::ProviderKind::Claude)
            .expect("name"),
    );
    let err = fleet.provision(bb).await.expect_err("not a repo secret");
    assert!(err.to_string().contains("repository secret"), "{err}");
}

#[tokio::test]
async fn machines_carry_their_owner_and_only_their_owners_secrets() {
    let (fleet, fake, ledger) = fleet(Duration::from_secs(300));
    let secret = |owner: &str| {
        crate::names::plan_secret(owner, "inst-1", aura_core_auth::ProviderKind::Claude)
            .expect("name")
    };
    for owner in [ALICE, BOB] {
        fake.set_secret(&crate::provider::HostSecret {
            name: secret(owner),
            value: zeroize::Zeroizing::new("unlinked".into()),
            domains: vec!["api.anthropic.com".into()],
            replace_in: Vec::new(),
        })
        .await
        .expect("secret");
    }
    let mut aa = request("aa", MachineOrigin::Fresh);
    aa.secrets = vec![secret(ALICE)];
    let view = fleet.provision(aa).await.expect("aa");
    assert_eq!(view.owner, ALICE);
    assert_eq!(
        view.machine.labels.get(LABEL_OWNER).map(String::as_str),
        Some(ALICE)
    );
    assert_eq!(fake.machine_secrets("aura-re36-aa"), vec![secret(ALICE)]);
    assert!(ledger
        .rows()
        .iter()
        .all(|(_, row)| row.owner.as_deref() == Some(ALICE)));

    // Bob's secret is refused for Alice's machine.
    let mut cc = request("cc", MachineOrigin::Fresh);
    cc.secrets = vec![secret(BOB)];
    let err = fleet.provision(cc).await.expect_err("foreign secret");
    assert!(err.to_string().contains("not its owner's plan"), "{err}");

    // Bob can't fork Alice's machine.
    let mut bb = request("bb", MachineOrigin::Fork("aura-re36-aa".into()));
    bb.owner = BOB.into();
    let err = fleet.provision(bb).await.expect_err("cross-owner fork");
    assert!(err.to_string().contains("another user's machine"), "{err}");
    // Alice can, and the fork keeps her secrets.
    let dd = request("dd", MachineOrigin::Fork("aura-re36-aa".into()));
    fleet.provision(dd).await.expect("same-owner fork");
    assert_eq!(fake.machine_secrets("aura-re36-dd"), vec![secret(ALICE)]);

    assert_eq!(fleet.views_of(ALICE).len(), 2);
    assert!(fleet.views_of(BOB).is_empty());
}

/// An agent's claim names its role and a day's life, and the fleet
/// claims an idle, awake machine again before that day is up
/// (`docs/cloud-isolation.md` I6).
#[tokio::test]
async fn an_agents_claim_lasts_a_day_and_is_renewed_before() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    let claims = Arc::new(Mutex::new(Vec::<NodeClaim>::new()));
    let seen = Arc::clone(&claims);
    fake.on_exec(Arc::new(move |_, _, stdin| {
        let Some(claim) = stdin.and_then(|s| serde_json::from_slice::<NodeClaim>(s).ok()) else {
            return crate::provider::ExecOutput::default();
        };
        let answer = claimed(&claim, NODE_PROTOCOL);
        seen.lock().push(claim);
        answer
    }));
    fleet
        .provision(request("aa", MachineOrigin::Fresh))
        .await
        .expect("provision");
    {
        let claims = claims.lock();
        assert_eq!(
            claims[0].role,
            Some(aura_core_protocol::cloud::NodeRole::Agent)
        );
        assert_eq!(claims[0].expires_in_secs, Some(NODE_TOKEN_LIFE.as_secs()));
    }
    let first = fleet.node_token("aa").expect("token");
    assert!(
        fleet.reclaim_stale().await.is_empty(),
        "a fresh claim stays"
    );

    if let Some(entry) = fleet.machines.lock().get_mut("aa") {
        entry.claimed_at = Instant::now().checked_sub(RECLAIM_AFTER);
    }
    assert_eq!(fleet.reclaim_stale().await, vec!["aa".to_string()]);
    assert_eq!(claims.lock().len(), 2);
    let second = fleet.node_token("aa").expect("token");
    assert_ne!(first.expose(), second.expose(), "a new token");
    assert!(fleet.reclaim_stale().await.is_empty());
}

/// An agent's machine never lists the merge queue runner's token, the
/// only one with `workflows` write (I8).
#[tokio::test]
async fn the_runners_land_secret_is_refused_for_an_agent() {
    let (fleet, _, _) = fleet(Duration::from_secs(300));
    let mut cc = request("cc", MachineOrigin::Fresh);
    cc.repo_secret = Some(crate::names::repo_land_secret("inst-1", "acme/app"));
    let err = fleet.provision(cc).await.expect_err("the runner's secret");
    assert!(err.to_string().contains("member's"), "{err}");
}
