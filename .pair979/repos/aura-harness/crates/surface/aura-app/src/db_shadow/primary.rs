//! Entering `AURA_DB_MODE=primary`: Postgres becomes the record's truth
//! only once the copy verifies clean (the rule `aura db verify` exits 0
//! on). Then the sync's [`SyncStatus`] becomes the local store's write
//! gate, the lease is the long [`PRIMARY_LEASE`], and the header shows
//! the buffer while the database is offline. A check that fails leaves
//! the app in read mode for this run, and says why.

use aura_store_db::RocksStore;
use aura_store_shadow::{ShadowSync, SyncStatus, PRIMARY_LEASE};
use aura_ui::UiCommand;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, watch};

/// How often the header's sync line is looked at.
const SHOW_EVERY: Duration = Duration::from_secs(1);

/// `sync` in primary mode when its check passes, else as it was (read
/// mode), with the UI told why.
pub(super) async fn enter(
    sync: ShadowSync,
    store: &RocksStore,
    ui: &mpsc::Sender<UiCommand>,
    stopped: &watch::Receiver<bool>,
) -> ShadowSync {
    // Put right any copied row that isn't the local one first: the check
    // then judges the copy primary would start on.
    for report in sync.repair_domains().await {
        if let Err(err) = report {
            tracing::warn!(error = %err, "a store's copy couldn't be put right before the check");
        }
    }
    let refused = match sync.primary_check().await {
        Ok(_) => {
            let status = SyncStatus::default();
            match store.set_write_gate(Arc::new(status.clone())) {
                Ok(()) => {
                    tracing::info!(
                        "Postgres is primary: the local store is its write-ahead buffer"
                    );
                    tokio::spawn(show(status.clone(), ui.clone(), stopped.clone()));
                    return sync.with_lease(PRIMARY_LEASE).primary(status);
                }
                Err(err) => err.to_string(),
            }
        }
        Err(why) => why,
    };
    tracing::warn!(why = %refused, "AURA_DB_MODE=primary didn't start; running as read");
    let _ = ui.send(UiCommand::ShowWarning(warning(&refused))).await;
    sync
}

/// What the UI says when primary mode didn't start.
fn warning(why: &str) -> String {
    format!(
        "AURA_DB_MODE=primary didn't start, so this run is in read mode: {why}. \
         Run `aura db verify` to see more."
    )
}

/// Send the header's sync line each time it changes, until stopped.
async fn show(status: SyncStatus, ui: mpsc::Sender<UiCommand>, mut stopped: watch::Receiver<bool>) {
    let mut shown = None;
    loop {
        let line = status.line();
        if line != shown {
            if ui.send(UiCommand::SetDbSync(line.clone())).await.is_err() {
                return;
            }
            shown = line;
        }
        tokio::select! {
            () = tokio::time::sleep(SHOW_EVERY) => {}
            changed = stopped.changed() => {
                if changed.is_err() || *stopped.borrow() {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_warning_says_the_mode_it_runs_in_and_why() {
        let text = warning("verify didn't pass: 1 agent(s) disagree with Postgres");
        assert!(text.contains("read mode"), "{text}");
        assert!(text.contains("1 agent(s) disagree"), "{text}");
        assert!(text.contains("aura db verify"), "{text}");
    }

    #[tokio::test(start_paused = true)]
    async fn the_line_is_sent_once_per_change() {
        let status = SyncStatus::default();
        let (ui, mut seen) = mpsc::channel(8);
        let (stop, stopped) = watch::channel(false);
        let task = tokio::spawn(show(status.clone(), ui, stopped));
        tokio::time::advance(SHOW_EVERY).await;
        assert!(seen.try_recv().is_err(), "nothing to show while online");
        status.offline_for_tests(2);
        tokio::time::advance(SHOW_EVERY).await;
        match seen.recv().await {
            Some(UiCommand::SetDbSync(Some(line))) => {
                assert_eq!(line, "Database offline, 2 changes waiting to sync");
            }
            other => panic!("{other:?}"),
        }
        stop.send(true).unwrap();
        task.await.unwrap();
        assert!(seen.try_recv().is_err(), "nothing more without a change");
    }
}
