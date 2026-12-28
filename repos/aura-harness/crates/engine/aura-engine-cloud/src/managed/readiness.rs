//! A restarted hub can only power on an adopted slot through the fleet API.
//! Its acknowledgement comes before the node starts. Wait for the public
//! health handler without credentials. Only the subsequent claim authenticates
//! the node and binds it to the allocation.

use super::{
    bootstrap::is_slot_domain, send, CloudError, CloudResult, MachineInfo, ManagedProvider,
};
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(25);
const PROBE: Duration = Duration::from_secs(3);
const BODY_LIMIT: usize = 64 * 1024;

#[derive(serde::Deserialize)]
struct Health {
    status: String,
}

impl ManagedProvider {
    pub(super) async fn wait_for_health(&self, machine: &MachineInfo) -> CloudResult<()> {
        if !is_slot_domain(&machine.domain, &machine.name) {
            return Err(CloudError::UnconfirmedBootstrap(
                "cannot verify the managed node domain".into(),
            ));
        }
        let base = machine.url();
        #[cfg(test)]
        let base = self.health_origin.as_deref().unwrap_or(&base);
        let url = format!("{base}/health");
        let started = tokio::time::Instant::now();
        let mut attempts = 0;
        let ready = tokio::time::timeout(LIMIT, async {
            let mut delay = Duration::from_millis(200);
            loop {
                attempts += 1;
                if self.node_responds(&url).await {
                    break;
                }
                tokio::time::sleep(delay).await;
                delay = (delay * 2).min(Duration::from_secs(1));
            }
        })
        .await;
        tracing::info!(machine = %machine.name, attempts, ready = ready.is_ok(),
            ms = started.elapsed().as_millis(), "managed node readiness");
        ready.map_err(|_| CloudError::Node {
            node: machine.name.clone(),
            op: "health",
            message: format!(
                "the node did not answer /health within {}s. The VM was kept.",
                LIMIT.as_secs()
            ),
        })
    }

    async fn node_responds(&self, url: &str) -> bool {
        // The fleet client follows no redirects. Do not use agent_request:
        // neither the account bearer nor a hub grant belongs on this GET.
        let request = self
            .client
            .get(url)
            .timeout(PROBE)
            .header("cache-control", "no-cache");
        let Ok(response) = send(request).await else {
            return false;
        };
        response.status().is_success()
            && self
                .read_json::<Health>("health", response, BODY_LIMIT)
                .await
                .is_ok_and(|health| health.status == "ok")
    }
}
