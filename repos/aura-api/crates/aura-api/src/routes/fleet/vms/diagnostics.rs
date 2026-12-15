//! Only static labels and server-generated values may cross this boundary.
use super::Request;
use std::time::Instant;

pub(super) struct Diagnostic {
    pub(super) stage: &'static str,
    pub(super) cleanup: &'static str,
}

impl Default for Diagnostic {
    fn default() -> Self {
        Self {
            stage: "freshness",
            cleanup: "none",
        }
    }
}

pub(super) struct RequestLog {
    action: &'static str,
    id: Option<String>,
    started: Instant,
}

impl RequestLog {
    pub(super) fn start(request: &Request) -> Self {
        use ring::rand::{SecureRandom, SystemRandom};
        let action = match request {
            Request::Select {} => "select",
            Request::Bootstrap { .. } => "bootstrap",
            Request::List { .. } => "list",
            Request::Get { .. } => "get",
            Request::Cancel { .. } => "cancel",
            Request::Destroy { .. } => "destroy",
            Request::Hibernate { .. } => "hibernate",
            Request::Wake { .. } => "wake",
        };
        // Never inherit request fields or trust a client correlation header.
        let mut bytes = [0; 16];
        let id = SystemRandom::new()
            .fill(&mut bytes)
            .ok()
            .map(|()| hex::encode(bytes));
        let request_id = id.as_deref();
        tracing::info!(target: "aura_api::routes::fleet::vms", parent: None, action, request_id, outcome="started", "cloud_vm");
        Self {
            action,
            id,
            started: Instant::now(),
        }
    }
    pub(super) fn finish(self, diagnostic: &Diagnostic, refused: bool) {
        let action = self.action;
        let request_id = self.id.as_deref();
        let duration_ms = self.started.elapsed().as_millis();
        let Diagnostic { stage, cleanup } = diagnostic;
        if refused {
            tracing::warn!(target: "aura_api::routes::fleet::vms", parent: None, action, request_id, outcome="refused", stage, duration_ms, cleanup, "cloud_vm");
        } else {
            tracing::info!(target: "aura_api::routes::fleet::vms", parent: None, action, request_id, outcome="success", duration_ms, cleanup, "cloud_vm");
        }
    }
}
