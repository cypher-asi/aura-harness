//! The model the release feed asks: through a kernel the hub opens for a
//! service agent of its own, so every call is recorded, on the model the
//! hub's settings pick (`docs/release-feed.md`, "Model and prompt").

use crate::event_loop::channels::summaries::summary_model;
use crate::event_loop::subagents::{lock, AgentHub, TurnBase};
use crate::event_loop::titles::title_model;
use async_trait::async_trait;
use aura_agent::KernelModelGateway;
use aura_agent_kernel::Kernel;
use aura_core_types::AgentId;
use aura_exec_release_feed::{ClassifyError, LandingClassifier};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// Environment variable naming the model that classifies landings.
const MODEL_ENV: &str = "AURA_RELEASE_FEED_MODEL";
/// The name the service agent's id is the hash of.
const SERVICE_NAME: &[u8] = b"aura:release-feed";

/// The release feed's service agent.
pub(crate) fn service_agent() -> AgentId {
    AgentId::new(*blake3::hash(SERVICE_NAME).as_bytes())
}

/// The one kernel of the service agent in this process: one writer of its
/// record, whichever repo's feed asks. The queue service, the only caller,
/// starts once per process.
static KERNEL: Mutex<Option<Arc<Kernel>>> = Mutex::new(None);

/// Asks the hub's model through the service agent's kernel.
pub(crate) struct KernelClassifier {
    hub: Arc<AgentHub>,
    /// How long one call may take
    limit: Duration,
}

impl KernelClassifier {
    pub(crate) const fn new(hub: Arc<AgentHub>, limit: Duration) -> Self {
        Self { hub, limit }
    }

    /// The service agent's kernel, built on first use; a failure is
    /// tried again on the next call.
    fn kernel(&self) -> Result<Arc<Kernel>, ClassifyError> {
        let mut kept = KERNEL.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(kernel) = kept.as_ref() {
            return Ok(Arc::clone(kernel));
        }
        let kernel = self
            .hub
            .factory
            .service_kernel(service_agent())
            .map_err(|error| ClassifyError::Unavailable(format!("no kernel: {error:#}")))?;
        let kernel = Arc::new(kernel);
        *kept = Some(Arc::clone(&kernel));
        Ok(kernel)
    }
}

#[async_trait]
impl LandingClassifier for KernelClassifier {
    async fn ask(&self, system: &str, user: String) -> Result<String, ClassifyError> {
        let (config, model) = {
            let base = lock(&self.hub.base);
            (base.config.clone(), model_of(&base))
        };
        let request = aura_agent::titles::request(&model, system, user, &config)
            .map_err(|error| ClassifyError::Unavailable(error.to_string()))?;
        let gateway = KernelModelGateway::new(self.kernel()?);
        let response = gateway
            .answer(request, self.limit)
            .await
            .ok_or_else(|| ClassifyError::Unavailable("no answer".to_string()))?;
        Ok(response.message.text_content())
    }

    fn model(&self) -> String {
        model_of(&lock(&self.hub.base))
    }
}

/// `AURA_RELEASE_FEED_MODEL` when set, else the first Claude Haiku among
/// the routes Gate may use, else the model chat titles are written with,
/// else the turn's model.
fn model_of(base: &TurnBase) -> String {
    model_with(base, std::env::var(MODEL_ENV).ok().as_deref())
}

fn model_with(base: &TurnBase, configured: Option<&str>) -> String {
    if let Some(model) = configured.map(str::trim).filter(|m| !m.is_empty()) {
        return model.to_string();
    }
    let candidates: Vec<String> = base
        .gate
        .candidates
        .iter()
        .flatten()
        .map(|candidate| candidate.id.clone())
        .collect();
    let mut fallback = title_model(base.gate.classifier.clone());
    if fallback.trim().is_empty() {
        fallback.clone_from(&base.config.model);
    }
    summary_model(&candidates, fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_service_agent_is_the_same_on_every_run() {
        assert_eq!(service_agent(), service_agent());
        assert_ne!(service_agent(), AgentId::new([0; 32]));
    }
}
