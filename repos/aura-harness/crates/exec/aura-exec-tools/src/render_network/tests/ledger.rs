//! The spend ledger: its file, its month, and refusing to spend when it
//! can't be read.

use super::support::*;
use crate::render_network::{ApiCall, FixedClock, RenderApi, RenderError, RenderOp, SpendLedger};
use chrono::{TimeZone, Utc};
use std::sync::Arc;

#[tokio::test]
async fn rows_survive_a_restart_through_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("integrations").join("ledger.json");
    let ledger = SpendLedger::at(path.clone(), clock());
    {
        let mut locked = ledger.lock().await.unwrap();
        locked.record("job-1", AGENT, 12.5).await.unwrap();
        locked.set_cost("job-1", 14.0).await.unwrap();
    }
    let reopened = SpendLedger::at(path.clone(), clock());
    let rows = reopened.rows().await.unwrap();
    assert_eq!(rows, ledger.rows().await.unwrap());
    assert_eq!(rows[0].cost_credits, Some(14.0));
    assert!((reopened.lock().await.unwrap().month_total() - 14.0).abs() < 1e-9);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[tokio::test]
async fn only_this_month_counts() {
    let ledger = Arc::new(SpendLedger::in_memory(Arc::new(FixedClock(
        Utc.with_ymd_and_hms(2026, 11, 30, 23, 0, 0).unwrap(),
    ))));
    ledger
        .lock()
        .await
        .unwrap()
        .record("old", AGENT, 90.0)
        .await
        .unwrap();
    let rows = ledger.rows().await.unwrap();
    let december = SpendLedger::in_memory(clock());
    {
        let mut locked = december.lock().await.unwrap();
        locked.record("new", AGENT, 5.0).await.unwrap();
        assert!((locked.month_total() - 5.0).abs() < 1e-9);
    }
    assert_eq!(rows[0].month, "2026-11");
}

#[tokio::test]
async fn an_unreadable_ledger_refuses_spending_instead_of_starting_over() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ledger.json");
    std::fs::write(&path, b"{ not json").unwrap();
    let ledger = Arc::new(SpendLedger::at(path.clone(), clock()));
    assert!(matches!(
        ledger.lock().await,
        Err(RenderError::Ledger { .. })
    ));

    let fake = fake();
    let session = session_with(
        Arc::clone(&fake) as Arc<dyn RenderApi>,
        limits(),
        Arc::clone(&ledger),
    );
    let error = call_err(&session, RenderOp::CreateJob, job_args()).await;
    assert!(error.contains("Spending is refused"), "{error}");
    assert_eq!(fake.count(ApiCall::CreateJob), 0);
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"{ not json",
        "left as it was"
    );

    std::fs::remove_file(&path).unwrap();
    assert!(ledger.lock().await.is_ok(), "read again once fixed");
}
