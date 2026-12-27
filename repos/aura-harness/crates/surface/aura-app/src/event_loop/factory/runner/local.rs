//! The user's local mode: merges land on this computer only by the
//! user's choice (the HOST tab's Stop, `/cloud stop-runner`, `/local`, a
//! saved local choice), never because the runner is in trouble
//! (`docs/aura-in-the-cloud.md` P8). Handing the queue to this computer
//! must not depend on an answering cloud control plane.
//!
//! ## Invariants
//!
//! - While the runner owns the queue the hub runs no processor on it: its
//!   queue is a view of the runner's. The processor starts the first time
//!   the gate opens ([`RunnerHook::open_gate`]), and only once; after a
//!   return to the cloud it stays, its gate shut, landing nothing.
use super::{cloud, host, lock, status, RunnerHook};
use std::sync::atomic::Ordering;

pub(super) const FILE: &str = "merge-queue.local";

/// What starts the hub's processor of a repo with a runner, held until
/// merges first land here.
type StartProcessor = Box<dyn FnOnce() + Send>;

/// The hub's processor of a repo with a runner: given by the service,
/// started once the gate opens.
#[derive(Default)]
pub(super) struct LocalProcessor(std::sync::Mutex<Option<StartProcessor>>);

impl RunnerHook {
    /// Start the hub's processor with `start` once merges land here: now
    /// when they do already (a saved local choice), else the first time
    /// the gate opens. Until then the queue is a view, with no processor.
    pub(in crate::event_loop::factory) fn start_processor_when_local(&self, start: StartProcessor) {
        let mut slot = lock(&self.processor.0);
        if self.gate.load(Ordering::SeqCst) {
            drop(slot);
            start();
            return;
        }
        *slot = Some(start);
    }

    /// Let merges land here, behind the lease, and start the hub's
    /// processor if it doesn't run yet. The gate is opened first, so a
    /// start given meanwhile ([`Self::start_processor_when_local`]) sees
    /// it open: the processor starts exactly once.
    pub(super) fn open_gate(&self) {
        self.gate.store(true, Ordering::SeqCst);
        let start = lock(&self.processor.0).take();
        if let Some(start) = start {
            tracing::info!("Merges land on this computer by the user's choice; starting its merge queue processor");
            start();
        }
    }
}

impl RunnerHook {
    pub(super) async fn stop(&self) -> String {
        if self.follower {
            return "Only the controlling desktop can stop this runner.".into();
        }
        self.stop_generation.fetch_add(1, Ordering::SeqCst);
        let _operation = self.operation.lock().await;
        let _slot = match self.replace_intent().await {
            Ok(slot) => slot,
            Err(error) => return format!("Could not cancel pending handoff: {error}"),
        };
        let _submissions = self.submissions.write().await;
        // A transfer with no verified link leaves the former local runner
        // stopped with its gate shut. Stop cannot reconcile that journal.
        if self.unresolved_transfer().await {
            return "Local admission closed; verify ownership and reconcile the runner first."
                .into();
        }
        let managed = lock(&self.status)
            .machine()
            .is_some_and(|name| super::managed::candidate_owner(&format!("runner:{name}")));
        if managed {
            let mut slot = self.link.write().await;
            if let Some(link) = slot.as_ref() {
                if let Err(why) = link.switch_local().await {
                    return format!("The cloud queue remains linked: {why}");
                }
                slot.take();
            }
        }
        let dir = &self.queue_dir;
        let saved =
            std::fs::create_dir_all(dir).and_then(|()| std::fs::write(dir.join(FILE), b"local\n"));
        // Cancel even a runner still starting; a late answer cannot close the gate.
        self.local_token().cancel();
        let note = self.stop_here().await;
        match saved {
            Ok(()) => note,
            Err(error) => format!("{note} Could not save the local choice for restart: {error}"),
        }
    }

    /// Stop the cloud runner for the user and land on this computer,
    /// behind the lease: the user's choice, never the app's.
    pub(super) async fn stop_here(&self) -> String {
        let link = {
            let mut slot = self.link.write().await;
            self.show(status::Shown::stopped);
            slot.take()
        };
        if let Some(link) = &link {
            link.take_local();
        }
        self.open_gate();
        self.wake.notify_one();
        let machine = lock(&self.status).machine();
        if let (Some(link), Some(machine), Some(cloud)) = (link, machine, cloud()) {
            tokio::spawn(async move {
                let cleanup = host::stop_runner(&cloud, &link, &machine);
                match tokio::time::timeout(std::time::Duration::from_secs(10), cleanup).await {
                    Ok(said) => tracing::info!(%said, "Cloud runner handback"),
                    Err(_) => {
                        tracing::warn!(%machine, "Cloud runner cleanup timed out; local landing still waits for its lease");
                    }
                }
            });
        }
        "Merge queues are set to run on this computer. Landing waits for any live cloud runner's lease to be released or expire; cloud shutdown is best effort.".to_string()
    }
}
