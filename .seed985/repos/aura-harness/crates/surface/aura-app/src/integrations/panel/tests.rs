//! The panel's list goes out at once and fills in as each check comes
//! back: a slow, hung or panicking integration holds up none of the
//! others, and a second opening starts from the kept checks.

use super::super::ui::answer;
use super::super::Integrations;
use super::CheckCache;
use async_trait::async_trait;
use aura_engine_integrations::builtin::BuiltinOptions;
use aura_engine_integrations::{
    Check, HealthReport, Integration, IntegrationContext, IntegrationError, IntegrationId,
    Manifest, MemorySecrets, Registry, Status,
};
use aura_ui::events::{IntegrationAction, IntegrationState, IntegrationView};
use aura_ui::UiCommand;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Notify};

/// How a fake's status behaves.
enum Behaves {
    /// Answers at once
    Quick,
    /// Answers once its gate is opened
    Gated(Arc<Notify>),
    /// Never answers
    Hangs,
    /// Panics
    Panics,
}

/// An integration that needs no sign-in, so it is connected once its
/// status answers.
struct Fake {
    manifest: Manifest,
    behaves: Behaves,
}

fn fake(id: &str, behaves: Behaves) -> Arc<dyn Integration> {
    let manifest = Manifest::new(IntegrationId::new(id).unwrap(), id);
    Arc::new(Fake { manifest, behaves })
}

#[async_trait]
impl Integration for Fake {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    async fn status(&self, ctx: &IntegrationContext) -> Status {
        match &self.behaves {
            Behaves::Quick => {}
            Behaves::Gated(gate) => gate.notified().await,
            Behaves::Hangs => std::future::pending::<()>().await,
            Behaves::Panics => panic!("a status that panics"),
        }
        aura_engine_integrations::default_status(&self.manifest, ctx)
    }

    async fn health(&self, _ctx: &IntegrationContext) -> Result<HealthReport, IntegrationError> {
        Ok(HealthReport::new("ok"))
    }
}

fn service(fakes: Vec<Arc<dyn Integration>>, timeout: Duration) -> Arc<Integrations> {
    let mut registry = Registry::new(Arc::new(MemorySecrets::default())).with_timeout(timeout);
    for fake in fakes {
        registry.add(fake).unwrap();
    }
    Arc::new(Integrations::with_registry(
        registry,
        BuiltinOptions::default(),
    ))
}

fn state(rows: &[IntegrationView], id: &str) -> IntegrationState {
    rows.iter().find(|row| row.id == id).unwrap().state
}

/// Open the tab: a Refresh answered on its own task, its lists on the
/// returned receiver.
fn open(service: &Arc<Integrations>) -> mpsc::Receiver<UiCommand> {
    let (commands, lists) = mpsc::channel(256);
    let refresh = IntegrationAction::Refresh;
    tokio::spawn(answer(
        Arc::clone(service),
        commands,
        String::new(),
        refresh,
    ));
    lists
}

/// The next list sent; a test waiting longer than this has failed.
async fn next(lists: &mut mpsc::Receiver<UiCommand>) -> Vec<IntegrationView> {
    let sent = tokio::time::timeout(Duration::from_secs(10), lists.recv()).await;
    match sent.expect("a list in time").expect("the channel open") {
        UiCommand::SetIntegrations(rows) => rows,
        other => panic!("not a list: {other:?}"),
    }
}

/// The first list sent that `done` holds for.
async fn until(
    lists: &mut mpsc::Receiver<UiCommand>,
    done: impl Fn(&[IntegrationView]) -> bool,
) -> Vec<IntegrationView> {
    loop {
        let rows = next(lists).await;
        if done(&rows) {
            return rows;
        }
    }
}

#[tokio::test]
async fn a_slow_integration_holds_up_neither_the_list_nor_the_others() {
    let gate = Arc::new(Notify::new());
    let slow = fake("slow", Behaves::Gated(Arc::clone(&gate)));
    let service = service(
        vec![slow, fake("quick", Behaves::Quick)],
        Duration::from_secs(10),
    );
    let mut lists = open(&service);

    let first = next(&mut lists).await;
    let ids: Vec<&str> = first.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids[..2], ["slow", "quick"], "every row, at once");
    assert_eq!(state(&first, "slow"), IntegrationState::Checking);
    assert_eq!(first[0].status, "checking…");

    let quick = until(&mut lists, |rows| {
        state(rows, "quick") != IntegrationState::Checking
    })
    .await;
    assert_eq!(state(&quick, "quick"), IntegrationState::Connected);
    assert_eq!(state(&quick, "slow"), IntegrationState::Checking);

    gate.notify_one();
    let filled = until(&mut lists, |rows| {
        state(rows, "slow") != IntegrationState::Checking
    })
    .await;
    assert_eq!(state(&filled, "slow"), IntegrationState::Connected);
}

#[tokio::test]
async fn a_hung_integration_fails_at_the_time_limit_and_the_others_fill_in() {
    let fakes = vec![fake("stuck", Behaves::Hangs), fake("quick", Behaves::Quick)];
    let service = service(fakes, Duration::from_millis(100));
    let started = Instant::now();
    let rows = service.panel().await;
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(state(&rows, "stuck"), IntegrationState::Failed);
    let stuck = rows.iter().find(|row| row.id == "stuck").unwrap();
    assert!(stuck.status.contains("took longer"), "{}", stuck.status);
    assert_eq!(state(&rows, "quick"), IntegrationState::Connected);
}

#[tokio::test]
async fn a_panicking_integration_fails_and_the_others_fill_in() {
    let fakes = vec![fake("boom", Behaves::Panics), fake("quick", Behaves::Quick)];
    let service = service(fakes, Duration::from_secs(10));
    let rows = service.panel().await;
    let boom = rows.iter().find(|row| row.id == "boom").unwrap();
    assert_eq!(boom.state, IntegrationState::Failed);
    assert_eq!(boom.status, super::CHECK_STOPPED);
    assert_eq!(state(&rows, "quick"), IntegrationState::Connected);
}

#[tokio::test]
async fn a_second_opening_starts_from_the_kept_checks() {
    let gate = Arc::new(Notify::new());
    let slow = fake("slow", Behaves::Gated(Arc::clone(&gate)));
    let service = service(
        vec![slow, fake("quick", Behaves::Quick)],
        Duration::from_secs(10),
    );
    gate.notify_one();
    service.refresh().await;

    // The slow one hangs this time; its last check still shows.
    let mut lists = open(&service);
    let first = next(&mut lists).await;
    assert!(
        first
            .iter()
            .all(|row| row.state != IntegrationState::Checking),
        "{first:?}"
    );
    assert_eq!(state(&first, "slow"), IntegrationState::Connected);
    assert_eq!(state(&first, "quick"), IntegrationState::Connected);
}

#[tokio::test]
async fn a_check_kept_is_never_replaced_by_one_started_before_it() {
    let cache = CheckCache::default();
    let (older, newer) = (cache.start(), cache.start());
    let check = |connected: bool| Check {
        status: if connected {
            Status::Connected {
                via: "new".to_string(),
            }
        } else {
            Status::NotConnected {
                hint: "old".to_string(),
            }
        },
        stored: false,
    };
    cache.keep("svc".to_string(), newer, check(true));
    cache.keep("svc".to_string(), older, check(false));
    assert_eq!(cache.get("svc"), Some(check(true)));
}

#[tokio::test]
async fn an_actions_note_goes_out_in_the_first_list() {
    let service = service(vec![fake("quick", Behaves::Quick)], Duration::from_secs(10));
    let (commands, mut lists) = mpsc::channel(256);
    let test = IntegrationAction::Test;
    tokio::spawn(answer(
        Arc::clone(&service),
        commands,
        "quick".to_string(),
        test,
    ));
    let first = next(&mut lists).await;
    let quick = first.iter().find(|row| row.id == "quick").unwrap();
    let said = quick
        .note
        .as_ref()
        .map(|note| (note.text.as_str(), note.ok));
    assert_eq!(said, Some(("ok", true)));
}
