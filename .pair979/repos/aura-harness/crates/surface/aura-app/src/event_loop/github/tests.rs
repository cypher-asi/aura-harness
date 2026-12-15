//! `/github` with aura-api faked: the wait for a connect on tokio's
//! paused clock, and what the chat is told.

use super::api::{AskError, GithubUser};
use super::poll::{self, Waited, POLL_EVERY, POLL_FOR};
use super::*;
use async_trait::async_trait;
use aura_core_types::AgentId;
use aura_hub_client::github::{
    AppView, ConnectStart, ConnectedRepo, Connections, GithubAccount, Protection,
};
use aura_hub_client::HubApiError;
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::mpsc;

const INSTALL: &str = "https://github.com/apps/aura/installations/new?state=s";
const AUTHORIZE: &str = "https://github.com/login/oauth/authorize?state=s";

fn connections(linked_at_ms: Option<i64>, repos: &[&str]) -> Connections {
    Connections {
        app: AppView {
            slug: "aura".into(),
            bot_id: Some(1),
            app_id: Some(2),
        },
        account: linked_at_ms.map(|linked_at_ms| GithubAccount {
            id: 9,
            login: "octo".into(),
            linked_at_ms,
        }),
        repos: repos
            .iter()
            .enumerate()
            .map(|(at, name)| ConnectedRepo {
                full_name: (*name).to_string(),
                id: u64::try_from(at).unwrap() + 1,
                installation_id: 5,
                permission: "admin".into(),
            })
            .collect(),
    }
}

/// aura-api answering each `connections` from `answers`, then `after`.
struct Fake {
    answers: Mutex<VecDeque<Result<Connections, AskError>>>,
    after: Connections,
    calls: AtomicUsize,
    protected: Result<Protection, AskError>,
}

impl Fake {
    fn new(answers: Vec<Result<Connections, AskError>>, after: Connections) -> Self {
        Self {
            answers: Mutex::new(answers.into()),
            after,
            calls: AtomicUsize::new(0),
            protected: Err(AskError::SignedOut),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl GithubUser for Fake {
    async fn connect(&self) -> Result<ConnectStart, AskError> {
        Ok(ConnectStart {
            install_url: INSTALL.into(),
            authorize_url: AUTHORIZE.into(),
            expires_at_ms: i64::MAX,
        })
    }

    async fn connections(&self) -> Result<Connections, AskError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let next = self.answers.lock().pop_front();
        next.unwrap_or_else(|| Ok(self.after.clone()))
    }

    async fn disconnect(&self) -> Result<(), AskError> {
        Ok(())
    }

    async fn protect(&self, _ask: &ProtectAsk) -> Result<Protection, AskError> {
        self.protected.clone()
    }
}

fn repo(name: &str) -> RepoRef {
    RepoRef::from_full_name(name).unwrap()
}

#[tokio::test(start_paused = true)]
async fn the_wait_ends_when_a_newer_link_shows() {
    let fake = Fake::new(
        vec![
            Ok(connections(None, &[])),
            Err(AskError::Api(HubApiError::Transport("down".into()))),
            Ok(connections(Some(100), &[])),
        ],
        connections(Some(200), &["o/r"]),
    );
    let begun = tokio::time::Instant::now();
    let waited = poll::wait_for_link(&fake, Some(100), POLL_FOR).await;
    assert_eq!(waited, Waited::Linked(connections(Some(200), &["o/r"])));
    assert_eq!(fake.calls(), 4, "a failure and the old link are asked past");
    assert_eq!(begun.elapsed(), POLL_EVERY * 4);
}

#[tokio::test(start_paused = true)]
async fn with_no_link_before_any_link_ends_the_wait() {
    let fake = Fake::new(Vec::new(), connections(Some(1), &[]));
    let waited = poll::wait_for_link(&fake, None, POLL_FOR).await;
    assert!(matches!(waited, Waited::Linked(_)));
    assert_eq!(fake.calls(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_wait_gives_up_when_the_links_expire() {
    let fake = Fake::new(Vec::new(), connections(Some(100), &[]));
    let begun = tokio::time::Instant::now();
    let waited = poll::wait_for_link(&fake, Some(100), Duration::from_secs(60)).await;
    assert_eq!(waited, Waited::Expired);
    assert_eq!(begun.elapsed(), Duration::from_secs(60));
    assert!((19..=20).contains(&fake.calls()), "{}", fake.calls());
    let said = notes::after_connect(&waited, Some(&repo("o/r")));
    assert!(said[0].contains("expired"), "{said:?}");
}

#[tokio::test(start_paused = true)]
async fn the_wait_never_outlasts_fifteen_minutes() {
    let fake = Fake::new(Vec::new(), connections(None, &[]));
    let begun = tokio::time::Instant::now();
    let waited = poll::wait_for_link(&fake, None, Duration::from_secs(3600)).await;
    assert_eq!(waited, Waited::Expired);
    assert_eq!(begun.elapsed(), POLL_FOR);
}

#[tokio::test(start_paused = true)]
async fn signing_out_stops_the_wait() {
    let fake = Fake::new(vec![Err(AskError::SignedOut)], connections(None, &[]));
    let waited = poll::wait_for_link(&fake, None, POLL_FOR).await;
    assert_eq!(waited, Waited::Stopped(AskError::SignedOut));
    let said = notes::after_connect(&waited, None);
    assert!(said[0].contains("aura login"), "{said:?}");
}

#[test]
fn the_budget_is_the_links_life_capped_at_fifteen_minutes() {
    assert_eq!(poll::budget(61_000, 1_000), Duration::from_secs(60));
    assert_eq!(poll::budget(i64::MAX, 0), POLL_FOR);
    assert_eq!(
        poll::budget(0, 1_000),
        POLL_FOR,
        "skewed clocks wait it all"
    );
}

#[test]
fn a_linked_repo_is_named_connected_and_a_missing_one_gets_the_install_link() {
    let waited = Waited::Linked(connections(Some(5), &["o/r", "o/s"]));
    let said = notes::after_connect(&waited, Some(&repo("O/R")));
    assert_eq!(said[0], "Connected GitHub @octo: 2 repositories");
    assert!(
        said[1].starts_with("O/R is connected; `/github protect`"),
        "{said:?}"
    );

    let said = notes::after_connect(&waited, Some(&repo("o/missing")));
    assert_eq!(
        said[1],
        "The Aura app isn't installed on o/missing: install it at \
         https://github.com/apps/aura/installations/new."
    );
    assert_eq!(notes::after_connect(&waited, None).len(), 1);
}

/// Every system message `rx` holds.
fn said(rx: &mut mpsc::Receiver<UiCommand>) -> Vec<String> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|command| match command {
            UiCommand::ForAgent { command, .. } => match *command {
                UiCommand::ShowMessage(message) => Some(message.content),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn connect_shows_the_links_then_the_link_and_the_channels_repo() {
    let fake = Arc::new(Fake::new(
        vec![
            Ok(connections(Some(100), &[])),
            Ok(connections(Some(100), &[])),
        ],
        connections(Some(300), &["o/r"]),
    ));
    let (tx, mut rx) = mpsc::channel(16);
    let ui = AgentUi::new(tx, AgentId::generate());
    let target = Target {
        repo: Some("o/r".into()),
        folder: None,
    };
    connect(fake.clone(), ui, target, 50).await;
    let said = said(&mut rx);
    assert_eq!(
        said[0],
        format!(
            "Connect GitHub: open {INSTALL} to install the Aura app on your repositories. \
             Already installed? Open {AUTHORIZE}."
        )
    );
    assert_eq!(said[1], "Connected GitHub @octo: 1 repository");
    assert!(said[2].starts_with("o/r is connected"), "{said:?}");
    assert_eq!(
        fake.calls(),
        3,
        "the link before, the same link, the new one"
    );
}

#[test]
fn status_lists_twenty_repositories_and_counts_the_rest() {
    let names: Vec<String> = (0..25).map(|n| format!("o/r{n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let note = notes::status(&connections(Some(1), &names), Some(&repo("o/r24")));
    let lines: Vec<&str> = note.lines().collect();
    assert_eq!(lines[0], "GitHub @octo: 25 repositories");
    assert_eq!(lines.len(), 1 + notes::LISTED + 2);
    assert_eq!(lines[21], "  … and 5 more");
    assert!(lines[22].starts_with("o/r24 is connected"));
    let none = notes::status(&connections(None, &[]), None);
    assert!(none.contains("/github connect"), "{none}");
}

fn refused(code: &str, detail: serde_json::Value) -> AskError {
    AskError::Api(HubApiError::Refused {
        status: 409,
        code: code.into(),
        message: "Turn on rulesets in the org settings.".into(),
        detail,
    })
}

#[tokio::test]
async fn protect_says_the_ruleset_the_one_manual_step_or_who_may() {
    let mut fake = Fake::new(Vec::new(), connections(Some(1), &["o/r"]));
    fake.protected = Ok(Protection {
        ruleset_id: 4,
        url: "https://github.com/o/r/rules/4".into(),
        created: true,
    });
    let (tx, mut rx) = mpsc::channel(16);
    let ui = AgentUi::new(tx, AgentId::generate());
    let target = || Target {
        repo: Some("o/r".into()),
        folder: None,
    };
    protect(Arc::new(fake), ui.clone(), target(), "main".into()).await;
    assert_eq!(
        said(&mut rx),
        ["main of o/r now lands only through the merge queue (ruleset https://github.com/o/r/rules/4)"]
    );

    let o_r = repo("o/r");
    let step = refused(
        aura_hub_client::github::codes::MANUAL_STEP,
        serde_json::json!({"url": "https://github.com/organizations/o/settings/rules"}),
    );
    assert_eq!(
        notes::protect_refused(&step, &o_r, "main"),
        "To protect main of o/r, one step is left: Turn on rulesets in the org settings. \
         https://github.com/organizations/o/settings/rules"
    );
    let admin = refused(
        aura_hub_client::github::codes::NO_ACCESS,
        serde_json::json!({}),
    );
    assert_eq!(
        notes::protect_refused(&admin, &o_r, "main"),
        "Only an admin of o/r can protect it."
    );

    let fake = Arc::new(Fake::new(Vec::new(), connections(None, &[])));
    let nowhere = Target {
        repo: None,
        folder: None,
    };
    protect(fake, ui, nowhere, "main".into()).await;
    assert_eq!(said(&mut rx), [notes::NO_REPO]);
}

#[test]
fn a_cloud_hub_without_a_sign_in_sends_the_user_to_a_device() {
    let note = notes::ask_error(&AskError::DeviceOnly, "connect");
    assert!(
        note.contains("/github connect from a signed-in device"),
        "{note}"
    );
}
