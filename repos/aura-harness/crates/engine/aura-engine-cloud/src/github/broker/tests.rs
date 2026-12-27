use super::*;

/// A broker that records what it was asked and answers as set.
struct FakeBroker {
    asks: Mutex<Vec<BrokerAsk>>,
    app_calls: Mutex<usize>,
    app: Mutex<Result<BrokerApp, BrokerError>>,
    /// What every mint answers: `Ok(statuses)` mints a token for the ask's
    /// repository, id 17, with `statuses` as given.
    mint: Mutex<Result<bool, BrokerError>>,
    full_name: Mutex<Option<String>>,
    overprivileged: Mutex<bool>,
}

impl FakeBroker {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            asks: Mutex::new(Vec::new()),
            app_calls: Mutex::new(0),
            app: Mutex::new(Ok(BrokerApp {
                slug: "cypher-asi-aura".into(),
                bot_id: Some(4242),
            })),
            mint: Mutex::new(Ok(true)),
            full_name: Mutex::new(None),
            overprivileged: Mutex::new(false),
        })
    }

    fn asked(&self) -> Vec<(Option<u64>, BrokerAccess)> {
        let asks = self.asks.lock();
        asks.iter().map(|a| (a.repository_id, a.access)).collect()
    }
}

#[async_trait]
impl TokenBroker for FakeBroker {
    async fn app(&self) -> Result<BrokerApp, BrokerError> {
        *self.app_calls.lock() += 1;
        self.app.lock().clone()
    }

    async fn mint(&self, ask: BrokerAsk) -> Result<BrokerToken, BrokerError> {
        self.asks.lock().push(ask.clone());
        let statuses = self.mint.lock().clone()?;
        let full_name = self.full_name.lock().clone();
        Ok(BrokerToken {
            token: Zeroizing::new(format!("ghs_{}", ask.access.as_str())),
            expires_at_ms: 1_893_456_000_000,
            repository_id: 17,
            full_name: full_name.unwrap_or_else(|| ask.repo.full_name()),
            workflows: ask.access == BrokerAccess::Land || *self.overprivileged.lock(),
            statuses: statuses && ask.access == BrokerAccess::Land,
        })
    }
}

fn repo() -> RepoRef {
    RepoRef::from_full_name("acme/app").expect("repo")
}

fn tokens(broker: &Arc<FakeBroker>) -> ApiRepoTokens {
    ApiRepoTokens::new(Arc::clone(broker) as Arc<dyn TokenBroker>).expect("tokens")
}

/// Each kind of mint asks the broker for its access, pinned to the id
/// when given, and gives the broker's token for the repository it names.
#[tokio::test]
async fn each_mint_asks_for_its_access_and_pin() {
    let broker = FakeBroker::new();
    let tokens = tokens(&broker);
    let member = tokens.mint(&repo()).await.expect("member");
    assert_eq!(member.token.as_str(), "ghs_member");
    assert_eq!(
        (member.repository_id, member.expires_at_ms),
        (17, 1_893_456_000_000)
    );
    assert_eq!(member.canonical, repo());
    tokens.mint_id(&repo(), 17).await.expect("member by id");
    let land = tokens.mint_land(&repo(), Some(17)).await.expect("land");
    assert_eq!(land.token.as_str(), "ghs_land");
    tokens.mint_land(&repo(), None).await.expect("land by name");
    let read = tokens.mint_read(&repo(), None).await.expect("read");
    assert_eq!(read.token.as_str(), "ghs_read");
    tokens
        .mint_read(&repo(), Some(17))
        .await
        .expect("read by id");
    assert_eq!(
        broker.asked(),
        [
            (None, BrokerAccess::Member),
            (Some(17), BrokerAccess::Member),
            (Some(17), BrokerAccess::Land),
            (None, BrokerAccess::Land),
            (None, BrokerAccess::Read),
            (Some(17), BrokerAccess::Read),
        ]
    );
    assert!(!format!("{land:?}").contains("ghs_"));
}

/// A land token without `statuses` still lands: the mint succeeds.
#[tokio::test]
async fn a_land_token_without_statuses_still_lands() {
    let broker = FakeBroker::new();
    *broker.mint.lock() = Ok(false);
    let land = tokens(&broker).mint_land(&repo(), None).await;
    assert_eq!(land.expect("land").token.as_str(), "ghs_land");
    assert_eq!(broker.asked(), [(None, BrokerAccess::Land)]);
}

/// A grant for another repository, another id or a malformed name is
/// refused.
#[tokio::test]
async fn unexpected_grants_are_invalid() {
    let broker = FakeBroker::new();
    let tokens = tokens(&broker);
    let mint = tokens.mint_id(&repo(), 18).await;
    assert!(
        matches!(mint, Err(GithubError::InvalidResponse { .. })),
        "{mint:?}"
    );
    for name in ["other/app", "acme/app/x", "acme"] {
        *broker.full_name.lock() = Some(name.into());
        let mint = tokens.mint(&repo()).await;
        assert!(
            matches!(mint, Err(GithubError::InvalidResponse { .. })),
            "{name}"
        );
    }
}

/// What minting a member's token gives while the broker refuses with
/// `refusal`.
async fn refused(refusal: BrokerError) -> GithubError {
    let broker = FakeBroker::new();
    *broker.mint.lock() = Err(refusal);
    tokens(&broker).mint(&repo()).await.expect_err("refused")
}

/// The refusals the user can act on become the errors the HOST tab and
/// boot console show: not connected tells the user to run
/// `/github connect`, not installed where to install the App.
#[tokio::test]
async fn refusals_the_user_can_act_on_say_what_to_do() {
    let err = refused(BrokerError::NotConnected).await;
    let repo = "acme/app".to_string();
    assert_eq!(err, GithubError::NotConnected { repo: repo.clone() });
    assert!(err.to_string().contains("run /github connect"), "{err}");
    let install_url = Some("https://x/install".to_string());
    let err = refused(BrokerError::NotInstalled {
        install_url: install_url.clone(),
    })
    .await;
    assert_eq!(err, GithubError::NotInstalled { repo, install_url });
}

/// No access is GitHub's 403; the broker unavailable or failing is a
/// transport error, as GitHub unreachable is.
#[tokio::test]
async fn other_refusals_map_to_api_and_transport_errors() {
    let message = |message: &str| message.to_string();
    let err = refused(BrokerError::NoAccess {
        message: message("not a collaborator"),
    })
    .await;
    let expected = GithubError::Api {
        op: "mint",
        status: 403,
        message: message("not a collaborator"),
    };
    assert_eq!(err, expected);
    for refusal in [
        BrokerError::Unavailable {
            message: message("down"),
        },
        BrokerError::Failed {
            message: message("down"),
        },
    ] {
        let expected = GithubError::Transport {
            op: "mint",
            message: message("down"),
        };
        assert_eq!(refused(refusal).await, expected);
    }
}

/// An install link the broker didn't give comes from the App's slug,
/// once known.
#[tokio::test]
async fn a_missing_install_link_comes_from_the_known_app() {
    let broker = FakeBroker::new();
    let tokens = tokens(&broker);
    *broker.mint.lock() = Err(BrokerError::NotInstalled { install_url: None });
    let before = tokens.mint(&repo()).await.expect_err("not installed");
    assert_eq!(
        before,
        GithubError::NotInstalled {
            repo: "acme/app".into(),
            install_url: None
        }
    );
    tokens.identity().await.expect("identity");
    let after = tokens.mint(&repo()).await.expect_err("not installed");
    let url = "https://github.com/apps/cypher-asi-aura/installations/new";
    assert!(after.to_string().contains(url), "{after}");
}

/// The App's bot is asked of the broker once it answers, then kept; a
/// failed lookup is asked again.
#[tokio::test]
async fn identity_is_cached_after_success() {
    let broker = FakeBroker::new();
    let tokens = tokens(&broker);
    *broker.app.lock() = Err(BrokerError::NotConnected);
    let err = tokens.identity().await.expect_err("not connected");
    assert_eq!(
        err,
        GithubError::NotConnected {
            repo: String::new()
        }
    );
    *broker.app.lock() = Ok(BrokerApp {
        slug: "cypher-asi-aura".into(),
        bot_id: Some(4242),
    });
    for _ in 0..3 {
        let bot = tokens.identity().await.expect("identity");
        assert_eq!(bot.login(), "cypher-asi-aura[bot]");
        assert_eq!(
            bot.email(),
            "4242+cypher-asi-aura[bot]@users.noreply.github.com"
        );
    }
    assert_eq!(
        *broker.app_calls.lock(),
        2,
        "one failure, one success, then cached"
    );
    let fresh = FakeBroker::new();
    *fresh.app.lock() = Ok(BrokerApp {
        slug: "Not A Slug".into(),
        bot_id: None,
    });
    let invalid = self::tokens(&fresh).identity().await;
    assert!(
        matches!(invalid, Err(GithubError::InvalidResponse { .. })),
        "{invalid:?}"
    );
}

#[tokio::test]
async fn an_overprivileged_grant_never_reaches_the_cloud_hub() {
    let broker = FakeBroker::new();
    *broker.overprivileged.lock() = true;
    let tokens = tokens(&broker);
    for result in [
        tokens.mint_read(&repo(), Some(17)).await,
        tokens.mint_id(&repo(), 17).await,
    ] {
        assert!(matches!(result, Err(GithubError::InvalidResponse { .. })));
    }
}
