//! Starting the build provider (`BLD1`, `docs/aura-in-the-cloud.md` P2)
//! once the app has its cloud hub, with `AURA_BUILD_SOURCE=cloud`: in the
//! background, once per app run. Until it is up, or when it can't start,
//! machines get the build pushed once into the runner's cache (P1), so a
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
    if cfg!(test) || hub.config().build_source != aura_config::BuildSource::Cloud {
        return;
    }
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let hub = Arc::clone(hub);
    tokio::spawn(async move {
        match hub.start_own_build_provider(&BootReporter::none()).await {
            Ok(Some(started)) => {
                info!(machine = %started.machine.name, "The build provider is up");
            }
            Ok(None) => {}
            Err(error) => {
                warn!(%error, "Could not start the build provider; machines get the pushed build");
            }
        }
    });
}
