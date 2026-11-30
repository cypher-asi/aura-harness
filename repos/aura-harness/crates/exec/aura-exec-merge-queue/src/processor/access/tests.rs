use super::*;
use crate::processor::tests::{open, processor, request};
use crate::processor::MergeQueue;
use crate::state::RunOutcome;
use crate::{Integrator, MergeEntry, MergeStatus};
use async_trait::async_trait;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

/// Lands every entry it runs, while its login works.
#[derive(Default)]
struct Login {
    refused: AtomicBool,
    runs: AtomicUsize,
}

#[async_trait]
impl Integrator for Login {
    async fn integrate(&self, entry: &MergeEntry) -> RunOutcome {
        self.runs.fetch_add(1, Ordering::SeqCst);
        RunOutcome::Merged {
            merged: format!("m-{}", entry.branch),
            note: "fast-forward".to_string(),
            pr: None,
        }
    }

    async fn push_access(&self) -> Option<Hold> {
        self.refused.load(Ordering::SeqCst).then(login_hold)
    }
}

fn login_hold() -> Hold {
    crate::integrate::access::login_hold(
        "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
    )
}

async fn held_reason(queue: &MergeQueue) -> Option<String> {
    queue.page(0).await.held
}

#[tokio::test]
async fn a_refused_login_holds_the_queue_before_anything_runs_and_access_ends_it() {
    let dir = tempfile::tempdir().unwrap();
    let login = Arc::new(Login::default());
    login.refused.store(true, Ordering::SeqCst);
    let queue = open(dir.path(), login.clone()).await;
    queue.enqueue(request("a")).await.unwrap();
    let (processor, _) = processor(&queue).await;
    let mut events = queue.subscribe();

    assert!(!processor.access_for_step().await, "no step while refused");
    assert_eq!(held_reason(&queue).await.as_deref(), Some(LOGIN_EXPIRED));
    assert!(matches!(events.try_recv(), Ok(QueueEvent::Changed)));
    let since = queue.page(0).await.hold.unwrap().since;

    // Still refused: the hold stays, from when it began, unannounced.
    assert!(!processor.check_access().await);
    assert_eq!(queue.page(0).await.hold.unwrap().since, since);
    assert!(events.try_recv().is_err());
    assert_eq!(login.runs.load(Ordering::SeqCst), 0, "nothing was tested");

    // Signed in again: the hold ends and the entry lands.
    login.refused.store(false, Ordering::SeqCst);
    assert!(processor.access_for_step().await);
    assert_eq!(held_reason(&queue).await, None);
    let merged = processor.process_next().await.unwrap().unwrap();
    assert_eq!(merged.status, MergeStatus::Merged);
}

#[tokio::test]
async fn working_access_leaves_other_holds_alone_and_an_idle_queue_is_not_checked() {
    let dir = tempfile::tempdir().unwrap();
    let login = Arc::new(Login::default());
    login.refused.store(true, Ordering::SeqCst);
    let queue = open(dir.path(), login.clone()).await;
    let (processor, _) = processor(&queue).await;
    assert!(
        processor.access_for_step().await,
        "nothing waits: not checked"
    );
    assert_eq!(held_reason(&queue).await, None);

    let mut state = QueueState::default();
    let other = Hold {
        reason: "GitHub can't be reached".to_string(),
        ..login_hold()
    };
    state.hold = Some(other.clone());
    assert!(!end_login_hold(&mut state));
    assert_eq!(state.hold, Some(other));
    assert!(hold_for_login(&mut state, login_hold()));
    assert!(end_login_hold(&mut state));
    assert_eq!(state.hold, None);
}
