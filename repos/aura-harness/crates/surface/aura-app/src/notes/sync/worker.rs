//! The worker's loop: inputs, due passes, and what each pass's result
//! means for the next one and for the UI.

use super::{Linked, SyncEvent, SyncInput, WorkerSetup};
use crate::notes::Input;
use aura_core_notes::RootId;
use aura_store_notes::sync::http::{HttpCloud, HttpConfig};
use aura_store_notes::sync::schedule::{next_pass, Next, AFTER_SAVE};
use aura_store_notes::sync::{sync_root, CloudError, Pass, PassReport, SyncState};
use aura_store_notes::trash::Trash;
use aura_store_notes::Roots;
use aura_ui::events::{NotesUpdate, RootSync, SyncStatus};
use aura_ui::UiCommand;
use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

/// How long after the user's last request Notes counts as in front.
const FOCUS_WINDOW: Duration = Duration::from_secs(60);

pub(super) struct Worker {
    pub(super) setup: WorkerSetup,
    token: Option<String>,
    cloud: Option<HttpCloud>,
    roots: Vec<Linked>,
    due: HashMap<RootId, Instant>,
    shown: HashMap<RootId, (Option<String>, SyncStatus)>,
    touched: Option<Instant>,
}

pub(super) fn run(setup: WorkerSetup, rx: &mpsc::Receiver<SyncInput>) {
    let mut worker = Worker {
        setup,
        token: None,
        cloud: None,
        roots: Vec::new(),
        due: HashMap::new(),
        shown: HashMap::new(),
        touched: None,
    };
    loop {
        let input = match worker.due.values().min() {
            Some(due) => rx.recv_timeout(due.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match input {
            Ok(SyncInput::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(input) => worker.handle(input),
            Err(RecvTimeoutError::Timeout) => {}
        }
        worker.run_due();
    }
}

impl Worker {
    fn handle(&mut self, input: SyncInput) {
        let now = Instant::now();
        match input {
            SyncInput::Token(token) => self.set_token(token),
            SyncInput::Roots(roots) => self.set_roots(roots),
            SyncInput::Link { root, name } => self.link(&root, &name),
            SyncInput::Saved => {
                for due in self.due.values_mut() {
                    *due = (*due).min(now + AFTER_SAVE);
                }
            }
            SyncInput::Touched => self.touched = Some(now),
            SyncInput::Show => {
                for (root, (library, state)) in &self.shown {
                    self.tell(root, library.clone(), state.clone());
                }
            }
            SyncInput::Stop => {}
        }
    }

    fn set_token(&mut self, token: Option<String>) {
        if token == self.token {
            return;
        }
        self.token = token;
        self.cloud = None;
        let ids: Vec<(RootId, String)> = self
            .roots
            .iter()
            .map(|l| (l.root.id.clone(), l.name.clone()))
            .collect();
        for (id, name) in ids {
            if self.token.is_some() {
                self.due.insert(id, Instant::now());
            } else {
                self.due.remove(&id);
                self.show(&id, Some(name), SyncStatus::SignedOut);
            }
        }
    }

    fn set_roots(&mut self, roots: Vec<Linked>) {
        let now = Instant::now();
        for linked in &roots {
            let same = self.roots.iter().any(|old| old == linked);
            if !same || !self.due.contains_key(&linked.root.id) {
                self.due.insert(linked.root.id.clone(), now);
            }
        }
        self.due
            .retain(|id, _| roots.iter().any(|l| &l.root.id == id));
        self.shown
            .retain(|id, _| roots.iter().any(|l| &l.root.id == id));
        self.roots = roots;
    }

    /// The client for the token held; `None` while signed out.
    pub(super) fn cloud(&mut self) -> Option<&HttpCloud> {
        if self.cloud.is_none() {
            let config = HttpConfig {
                base_url: self.setup.base_url.clone(),
                token: self.token.clone()?,
                device_id: self.setup.device_id.clone(),
            };
            self.cloud = HttpCloud::new(config)
                .map_err(|error| tracing::warn!(%error, "the notes sync client didn't start"))
                .ok();
        }
        self.cloud.as_ref()
    }

    fn run_due(&mut self) {
        let now = Instant::now();
        let due: Vec<Linked> = self
            .roots
            .iter()
            .filter(|l| self.due.get(&l.root.id).is_some_and(|at| *at <= now))
            .cloned()
            .collect();
        for linked in due {
            self.pass(&linked);
        }
    }

    fn pass(&mut self, linked: &Linked) {
        let result = self.sync(linked);
        let focused = self.touched.is_some_and(|at| at.elapsed() < FOCUS_WINDOW);
        let id = linked.root.id.clone();
        let name = Some(linked.name.clone());
        match next_pass(&result, focused) {
            Next::In(wait) => {
                self.due.insert(id.clone(), Instant::now() + wait);
                self.show(&id, name, status_of(&result));
            }
            Next::UntilSignedIn => {
                // The token was refused: every root waits for a new one.
                self.cloud = None;
                let ids: Vec<(RootId, String)> = self
                    .roots
                    .iter()
                    .map(|l| (l.root.id.clone(), l.name.clone()))
                    .collect();
                for (other, name) in ids {
                    self.due.remove(&other);
                    self.show(&other, Some(name), SyncStatus::SignedOut);
                }
            }
            Next::StopRoot => {
                self.due.remove(&id);
                self.show(&id, None, SyncStatus::LibraryGone);
                let _ = self.setup.inbox.send(Input::Synced(SyncEvent::Gone(id)));
            }
        }
    }

    /// One pass of `linked`, its state loaded and kept.
    fn sync(&mut self, linked: &Linked) -> Result<PassReport, CloudError> {
        let file = self
            .setup
            .state_dir
            .join(format!("{}.json", linked.root.id));
        let mut state = SyncState::load(&file)
            .filter(|state| state.library == linked.library)
            .unwrap_or_else(|| SyncState::linked(&linked.library));
        let trash = Trash::open(&self.setup.trash_dir)
            .map_err(|e| CloudError::Transfer(format!("the notes trash: {e}")))?;
        let roots = Roots::new(vec![linked.root.clone()]);
        let device = self.setup.device_name.clone();
        let Some(cloud) = self.cloud() else {
            return Err(CloudError::SignedOut);
        };
        let pass = Pass {
            root: &roots.all()[0],
            roots: &roots,
            cloud,
            trash: &trash,
            device: &device,
            now_ms: crate::notes::service::now_ms(),
        };
        let result = sync_root(&pass, &mut state);
        if let Err(error) = state.save(&file) {
            tracing::warn!(%error, root = %linked.root.id, "keeping a notes sync state failed");
        }
        result
    }

    /// Show `root`'s `state` unless it is shown already.
    pub(super) fn show(&mut self, root: &RootId, library: Option<String>, state: SyncStatus) {
        let shown = (library, state);
        let same = match (self.shown.get(root), &shown.1) {
            (Some((_, SyncStatus::Synced { .. })), SyncStatus::Synced { .. }) => true,
            (Some(old), _) => *old == shown,
            (None, _) => false,
        };
        if !same {
            self.tell(root, shown.0.clone(), shown.1.clone());
            self.shown.insert(root.clone(), shown);
        }
    }

    fn tell(&self, root: &RootId, library: Option<String>, state: SyncStatus) {
        let update = NotesUpdate::Sync(RootSync {
            root: root.clone(),
            library,
            state,
        });
        // A closed channel means the UI is gone.
        let _ = self.setup.commands.blocking_send(UiCommand::Notes(update));
    }
}

/// What the UI shows for a pass that ended in `result`.
fn status_of(result: &Result<PassReport, CloudError>) -> SyncStatus {
    match result {
        Ok(report) if report.root_missing => SyncStatus::MissingFolder,
        Ok(report) => match report.failed.first() {
            Some((path, why)) if !report.rerun => SyncStatus::Failed {
                message: format!("{path}: {why}"),
            },
            _ => SyncStatus::Synced {
                at_ms: crate::notes::service::now_ms(),
            },
        },
        Err(CloudError::Offline(_)) => SyncStatus::Offline,
        Err(CloudError::SignedOut) => SyncStatus::SignedOut,
        Err(CloudError::LibraryGone(_)) => SyncStatus::LibraryGone,
        Err(error) => SyncStatus::Failed {
            message: error.to_string(),
        },
    }
}
