//! The terminal UI's selection, kept between runs in the session's data
//! directory (see [`aura_ui_terminal::LastSelection`]). The file is read
//! and written on the blocking pool, never on an async worker thread.
//!
//! It is saved as it changes, not only on closing, so a crash keeps what
//! the user set up, such as a new channel group: the app hands each
//! change to [`Keeper::saver`], whose writer saves the newest waiting.
//! Closing waits for that writer, then saves once more, so the last save
//! is the selection the app closed on.

use aura_ui::selection::LastSelection;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::warn;

/// Where the selection is kept, and the writer saving its changes.
pub(crate) struct Keeper {
    path: PathBuf,
    writer: Option<JoinHandle<()>>,
}

impl Keeper {
    /// The selection kept in the data directory `data_dir`.
    pub(crate) fn in_dir(data_dir: &Path) -> Self {
        Self {
            path: LastSelection::file_in(data_dir),
            writer: None,
        }
    }

    /// The selection saved there; the default when there is none or it
    /// can't be read.
    pub(crate) async fn load(&self) -> LastSelection {
        let path = self.path.clone();
        tokio::task::spawn_blocking(move || LastSelection::load(&path))
            .await
            .unwrap_or_default()
    }

    /// Where to send each change of the selection to be saved. Starts the
    /// writer, which ends once every sender is dropped.
    pub(crate) fn saver(&mut self) -> mpsc::Sender<LastSelection> {
        let (tx, rx) = mpsc::channel::<LastSelection>();
        let path = self.path.clone();
        self.writer = Some(tokio::task::spawn_blocking(move || {
            while let Some(selection) = newest(&rx) {
                if let Err(e) = selection.save(&path) {
                    warn!(error = %e, path = %path.display(), "could not save the selection");
                }
            }
        }));
        tx
    }

    /// Wait for the writer, whose senders must be dropped by now, then
    /// save `selection`. A failure is logged: the next run then opens on
    /// its usual first screen, which is no reason to fail this one.
    pub(crate) async fn finish(self, selection: LastSelection) {
        if let Some(writer) = self.writer {
            if let Err(e) = writer.await {
                warn!(error = %e, "saving the selection as it changed did not finish");
            }
        }
        let path = self.path;
        let shown = path.display().to_string();
        match tokio::task::spawn_blocking(move || selection.save(&path)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => warn!(error = %e, path = %shown, "could not save the last selection"),
            Err(e) => warn!(error = %e, path = %shown, "saving the last selection did not finish"),
        }
    }
}

/// The newest selection waiting on `rx`, waiting for one when none is;
/// `None` once every sender is gone.
fn newest(rx: &mpsc::Receiver<LastSelection>) -> Option<LastSelection> {
    let mut selection = rx.recv().ok()?;
    while let Ok(newer) = rx.try_recv() {
        selection = newer;
    }
    Some(selection)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(channel: &str) -> LastSelection {
        LastSelection {
            channel: Some(channel.to_string()),
            ..LastSelection::default()
        }
    }

    #[test]
    fn only_the_newest_waiting_selection_is_taken() {
        let (tx, rx) = mpsc::channel();
        for channel in ["c1", "c2", "c3"] {
            tx.send(on(channel)).expect("open");
        }
        let taken = newest(&rx).and_then(|selection| selection.channel);
        assert_eq!(taken.as_deref(), Some("c3"));
        drop(tx);
        assert_eq!(newest(&rx), None);
    }

    #[tokio::test]
    async fn changes_are_saved_as_they_come_and_the_last_save_wins() {
        let dir = tempfile::tempdir().expect("temp dir");
        let mut keeper = Keeper::in_dir(dir.path());
        let saver = keeper.saver();
        saver.send(on("c1")).expect("open");
        drop(saver);
        let path = LastSelection::file_in(dir.path());
        keeper.finish(on("c2")).await;
        assert_eq!(LastSelection::load(&path), on("c2"));
    }

    #[tokio::test]
    async fn a_change_is_on_disk_before_closing() {
        let dir = tempfile::tempdir().expect("temp dir");
        let mut keeper = Keeper::in_dir(dir.path());
        let saver = keeper.saver();
        saver.send(on("c7")).expect("open");
        drop(saver);
        if let Some(writer) = keeper.writer.take() {
            writer.await.expect("the writer ends with its senders");
        }
        assert_eq!(keeper.load().await, on("c7"));
    }
}
