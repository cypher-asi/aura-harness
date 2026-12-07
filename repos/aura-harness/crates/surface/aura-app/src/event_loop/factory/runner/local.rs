//! Local handback must not depend on an answering cloud control plane.
use super::{cloud, host, lock, RunnerHook};
use std::path::Path;
use std::sync::atomic::Ordering;
use tokio_util::sync::CancellationToken;

pub(super) const FILE: &str = "merge-queue.local";

pub(super) fn requested(queue: &Path) -> CancellationToken {
    let token = CancellationToken::new();
    if queue.join(FILE).exists() {
        token.cancel();
    }
    token
}

impl RunnerHook {
    pub(super) async fn stop(&self) -> String {
        let dir = self.ladder_path.parent().unwrap_or_else(|| Path::new("."));
        let saved =
            std::fs::create_dir_all(dir).and_then(|()| std::fs::write(dir.join(FILE), b"local\n"));
        // Cancel even a runner still starting; a late answer cannot close the gate.
        self.local_token().cancel();
        let note = self.stop_because(None).await;
        match saved {
            Ok(()) => note,
            Err(error) => format!("{note} Could not save the local choice for restart: {error}"),
        }
    }

    pub(super) async fn stop_because(&self, why: Option<&str>) -> String {
        let link = {
            let mut slot = self.link.write().await;
            self.show(|shown| shown.stopped(why));
            slot.take()
        };
        if let Some(link) = &link {
            link.take_local();
        }
        self.gate.store(true, Ordering::SeqCst);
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
