//! Starting the build provider (`BLD1`, `docs/aura-in-the-cloud.md` P2)
//! once the app has its cloud hub: in the background, once per app run.
//! Until it is up, or when it can't start, machines get the build pushed once into the runner's cache (P1), so a
//! failure is only logged.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use aura_engine_cloud::hub::CloudHub;
use aura_engine_cloud::BootReporter;
use tracing::{info, warn};

/// Whether this app run started it already.
static STARTED: AtomicBool = AtomicBool::new(false);

/// Start `hub`'s build provider in the background, once.
pub(super) fn start(hub: &Arc<CloudHub>) {
    // Tests' hubs never make a provider machine behind their backs.
    if cfg!(test) {
        return;
    }
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let pid = std::process::id();
    info!(pid, "zid_startup provider_claim retry=false");
    let hub = Arc::clone(hub);
    tokio::spawn(async move {
        match hub.start_own_build_provider(&BootReporter::none()).await {
            Ok(Some(_)) => {
                info!(pid, "zid_startup provider_up");
            }
            Ok(None) => info!(pid, "zid_startup provider_skipped retry_suppressed=true"),
            Err(_) => {
                warn!(pid, "zid_startup provider_failed retry_suppressed=true");
            }
        }
    });
}
