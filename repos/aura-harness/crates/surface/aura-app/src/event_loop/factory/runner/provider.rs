//! Starting the build provider (`BLD1`, `docs/aura-in-the-cloud.md` P2)
//! once the app has its cloud hub: in the background, once per app run.
//! Until it is up, or when it can't start, machines get the build pushed once into the runner's cache (P1), so a
//! failure is only logged.

use aura_engine_cloud::zid_gate::ProviderStart;
use std::sync::Arc;

use aura_engine_cloud::hub::CloudHub;
use aura_engine_cloud::BootReporter;
use tracing::{info, warn};

/// Whether this app run started it already.
static STARTED: ProviderStart = ProviderStart::new();

/// Start `hub`'s build provider in the background, once.
pub(super) fn start(hub: &Arc<CloudHub>) {
    schedule(hub, false);
}

/// Retry only on a transition to a ZID owner, never on a timer.
pub(in crate::event_loop) fn retry_provider(hub: &Arc<CloudHub>) {
    schedule(hub, true);
}

fn schedule(hub: &Arc<CloudHub>, retry: bool) {
    // Tests' hubs never make a provider machine behind their backs.
    if cfg!(test) || hub.grant_backed() {
        return;
    }
    if STARTED.claimed() {
        return;
    }
    let pid = std::process::id();
    info!(pid, retry, "zid_startup provider_scheduled");
    let hub = Arc::clone(hub);
    tokio::spawn(async move {
        match hub
            .start_own_build_provider_once(&BootReporter::none(), &STARTED)
            .await
        {
            Ok(Some(_)) => {
                info!(pid, "zid_startup provider_up");
            }
            Ok(None) => {}
            Err(_) => {
                warn!(pid, "zid_startup provider_failed retry_suppressed=true");
            }
        }
    });
}
