use super::*;

#[tokio::test]
async fn a_project_on_github_gives_its_machine_a_repository_secret_and_the_bot() {
    let (hub, fake, dir, repo) = github_hub();
    let project = dir.path().join("project");
    project_repo(&project, Some("git@github.com:acme/proj.git"));
    let share = hub
        .share_repo(&request_in(&project), &BootReporter::none())
        .await
        .expect("share");
    assert_eq!(share.repo, Some(repo.clone()));
    let secret = share.secret.clone().expect("secret");
    assert!(names::is_repo_secret(&secret), "{secret}");
    assert_eq!(fake.secret_value(&secret).as_deref(), Some("ghs_secret"));
    assert_bot_claim(&share, &secret);
    assert!(hub.repo_status(&repo).is_some_and(|status| status.linked));

    // Not installed: the secret holds no token, and placing goes on.
    let other = dir.path().join("other");
    project_repo(&other, Some("https://github.com/acme/other.git"));
    let share = hub
        .share_repo(&request_in(&other), &BootReporter::none())
        .await
        .expect("share");
    let secret = share.secret.expect("secret");
    assert_eq!(
        fake.secret_value(&secret).as_deref(),
        Some(crate::repos::UNLINKED)
    );
    let status = hub
        .repo_status(share.repo.as_ref().expect("repo"))
        .expect("status");
    assert!(!status.linked);
    assert_eq!(
        status.install_url.as_deref(),
        Some("https://github.com/apps/aura-agents/installations/new")
    );

    // No origin, or one off GitHub: no secret, and still a branch.
    for (name, origin) in [
        ("local", None),
        ("gitlab", Some("https://gitlab.com/acme/proj.git")),
    ] {
        let project = dir.path().join(name);
        project_repo(&project, origin);
        let share = hub
            .share_repo(&request_in(&project), &BootReporter::none())
            .await
            .expect("share");
        assert!(share.repo.is_none() && share.secret.is_none(), "{name}");
        let claim = CloudHub::git_claim(Some("aura/scout-sc01"), None, None, None).expect("claim");
        assert_eq!((claim.remote_url, claim.env), (None, None));
    }
    assert_eq!(CloudHub::git_claim(None, Some(&repo), None, None), None);
}

/// A hub whose GitHub App is installed on `acme/proj`.
fn github_hub() -> (Arc<CloudHub>, FakeProvider, tempfile::TempDir, RepoRef) {
    let (hub, fake, dir) = hub();
    let tokens = Arc::new(crate::github::FakeRepoTokens::new("aura-agents"));
    let repo = RepoRef {
        owner: "acme".into(),
        name: "proj".into(),
    };
    tokens.install(&repo, "ghs_secret", now_ms() + 3_600_000);
    hub.set_repo_tokens(Some(tokens));
    (hub, fake, dir, repo)
}

/// The node is told the branch, the repository and the bot it commits as.
fn assert_bot_claim(share: &RepoShare, secret: &str) {
    let claim = CloudHub::git_claim(
        Some("aura/scout-sc01"),
        share.repo.as_ref(),
        share.secret.clone(),
        share.identity.as_ref(),
    )
    .expect("claim");
    assert_eq!(claim.branch, "aura/scout-sc01");
    assert_eq!(
        claim.remote_url.as_deref(),
        Some("https://github.com/acme/proj.git")
    );
    assert_eq!(claim.env.as_deref(), Some(secret));
    assert_eq!(claim.placeholder, None);
    assert_eq!(claim.author_name.as_deref(), Some("aura-agents[bot]"));
    assert_eq!(
        claim.author_email.as_deref(),
        Some("41000000+aura-agents[bot]@users.noreply.github.com")
    );
}

/// A project and its agent's machine, whose branch has two commits the
/// project lacks.
struct BranchFixture {
    hub: Arc<CloudHub>,
    _dir: tempfile::TempDir,
    project: PathBuf,
    machine: PathBuf,
    branch: &'static str,
    tip: String,
    agent: AgentId,
    placed: PlacedAgent,
}

async fn branch_fixture() -> BranchFixture {
    let (hub, fake, dir) = hub();
    let project = dir.path().join("project");
    project_repo(&project, None);
    let root = dir.path().join("vm");
    std::fs::create_dir_all(&root).expect("mkdir");
    let machine = root.join("workspace");
    test_git(
        dir.path(),
        &[
            "clone",
            "-q",
            &project.display().to_string(),
            &machine.display().to_string(),
        ],
    );
    test_git(&machine, &["update-ref", workspace::HUB_HEAD_REF, "HEAD"]);
    let branch = "aura/scout-sc01";
    test_git(&machine, &["checkout", "-q", "-b", branch]);
    test_commit(&machine, "b.txt", "agent work");
    let tip = test_commit(&machine, "c.txt", "more agent work");
    run_scripts_in(&fake, &root, &machine);
    let agent = AgentId::new([1; 32]);
    let placed = adopt_machine(&hub, &fake, agent, &project, Some(branch)).await;
    BranchFixture {
        hub,
        _dir: dir,
        project,
        machine,
        branch,
        tip,
        agent,
        placed,
    }
}

#[tokio::test]
async fn the_agents_commits_come_back_on_its_branch_once_each() {
    let BranchFixture {
        hub,
        _dir,
        project,
        machine,
        branch,
        tip,
        agent,
        placed,
    } = branch_fixture().await;
    let hex = agent.to_hex();

    assert_eq!(
        hub.fetch_commits(&hex, &placed).await,
        CommitsOutcome::Fetched {
            branch: branch.into(),
            commits: 2
        }
    );
    assert_eq!(
        test_git(&project, &["rev-parse", &format!("refs/heads/{branch}")]),
        tip
    );
    // The project's own branch and files are left as they were.
    assert_eq!(test_git(&project, &["branch", "--show-current"]), "main");
    assert!(!project.join("b.txt").exists());

    // What came is remembered: nothing new comes again.
    let placed = hub.placed_agent(agent).expect("placed");
    assert_eq!(placed.fetched_tip.as_deref(), Some(tip.as_str()));
    assert_eq!(hub.fetch_commits(&hex, &placed).await, CommitsOutcome::None);
    test_commit(&machine, "d.txt", "last");
    assert_eq!(
        hub.fetch_commits(&hex, &placed).await,
        CommitsOutcome::Fetched {
            branch: branch.into(),
            commits: 1
        }
    );

    // A branch checked out here is not moved under the user.
    test_git(&project, &["checkout", "-q", branch]);
    test_commit(&machine, "e.txt", "after the checkout");
    let placed = hub.placed_agent(agent).expect("placed");
    let CommitsOutcome::Kept { reason, .. } = hub.fetch_commits(&hex, &placed).await else {
        panic!("fetched into the checked-out branch");
    };
    assert!(reason.contains("checked out here"), "{reason}");

    // A placement from before agent branches has none to fetch.
    let legacy = PlacedAgent {
        branch: None,
        ..placed
    };
    assert_eq!(hub.fetch_commits(&hex, &legacy).await, CommitsOutcome::None);
}

#[tokio::test]
async fn a_machine_is_told_to_credit_its_agent_and_the_user() {
    use aura_core_types::commit_credit::{CreditMode, GitHubAccount};
    let (hub, _fake, dir, _repo) = github_hub();
    let project = dir.path().join("project");
    project_repo(&project, Some("git@github.com:acme/proj.git"));
    let share = hub
        .share_repo(&request_in(&project), &BootReporter::none())
        .await
        .expect("share");
    let claim_for = |hub: &CloudHub| {
        let mut git = CloudHub::git_claim(
            Some("aura/scout-sc01"),
            share.repo.as_ref(),
            share.secret.clone(),
            share.identity.as_ref(),
        );
        hub.add_commit_credit(&mut git, Some("SC01"), share.identity.as_ref());
        git.expect("claim").credit
    };

    // Before the user's account is known: the agent authors, no co-author.
    let alone = claim_for(&hub).expect("the bot is known");
    let author = alone.author.expect("author");
    assert_eq!(author.name, "SC01 (aura)");
    assert_eq!(
        author.email,
        "41000000+aura-agents[bot]@users.noreply.github.com"
    );
    assert!(alone.co_authors.is_empty(), "no email is made up");

    let user = GitHubAccount {
        login: "real-n3o".into(),
        id: 4242,
        name: Some("n3o".into()),
    };
    hub.set_commit_user(Some(user), CreditMode::AgentAuthor);
    let both = claim_for(&hub).expect("credit");
    assert_eq!(
        both.co_authors[0].signature(),
        "n3o <4242+real-n3o@users.noreply.github.com>"
    );
    // It goes to the machine with the claim, as JSON.
    let mut git = CloudHub::git_claim(Some("b"), None, None, share.identity.as_ref());
    hub.add_commit_credit(&mut git, Some("SC01"), share.identity.as_ref());
    let json = serde_json::to_string(&git).expect("json");
    assert!(
        json.contains("4242+real-n3o@users.noreply.github.com"),
        "{json}"
    );
}

/// A managed machine's claim has no git settings: the credit reaches its
/// node with each turn's request instead.
#[tokio::test]
async fn a_turn_tells_the_node_whom_to_credit() {
    use super::super::request::{chat_request, TurnAsk};
    use aura_core_types::commit_credit::{CreditMode, GitHubAccount, GitPerson};
    let (hub, _fake, _dir, _repo) = github_hub();
    let agent = AgentId::new([7; 32]);
    let hex = agent.to_hex();
    let mut placed = placed_stub();
    placed.code = Some("RUS1027".into());
    hub.placements.lock().agents.insert(hex.clone(), placed);
    hub.set_commit_user(
        Some(GitHubAccount {
            login: "real-n3o".into(),
            id: 4242,
            name: Some("n3o".into()),
        }),
        CreditMode::AgentAuthor,
    );

    let credit = hub.turn_credit(&hex).await.expect("the bot is known");
    assert_eq!(
        credit.author.as_ref().map(GitPerson::signature).as_deref(),
        Some("RUS1027 (aura) <41000000+aura-agents[bot]@users.noreply.github.com>")
    );
    assert_eq!(
        credit.co_authors[0].signature(),
        "n3o <4242+real-n3o@users.noreply.github.com>"
    );
    let ask = TurnAsk {
        commit_credit: Some(credit.clone()),
        ..TurnAsk::default()
    };
    let request = chat_request(agent, &ask);
    assert_eq!(request.workspace.commit_credit, Some(credit));
    let json = serde_json::to_string(&request).expect("json");
    assert!(json.contains("RUS1027 (aura)"), "{json}");

    // A turn with no credit sends no field: an older node sees no change.
    let plain = serde_json::to_string(&chat_request(agent, &TurnAsk::default())).expect("json");
    assert!(!plain.contains("commit_credit"), "{plain}");
}

/// Without the App's bot no email is made up: the turn says nothing and
/// the node's git tools commit as they can.
#[tokio::test]
async fn a_turn_names_no_credit_without_the_bot() {
    let (hub, _fake, _dir) = hub();
    let agent = AgentId::new([7; 32]);
    hub.placements
        .lock()
        .agents
        .insert(agent.to_hex(), placed_stub());
    assert_eq!(hub.turn_credit(&agent.to_hex()).await, None);
}

fn placed_stub() -> PlacedAgent {
    PlacedAgent {
        zns: "0://scout".into(),
        name: "scout".into(),
        code: None,
        project: "p1".into(),
        project_dir: PathBuf::from("/nowhere"),
        machine: "aura-vm-test".into(),
        region: None,
        owner: None,
        owner_name: None,
        branch: None,
        repo: None,
        fetched_tip: None,
        children: Vec::new(),
        turn: None,
        slept_ms: None,
    }
}
