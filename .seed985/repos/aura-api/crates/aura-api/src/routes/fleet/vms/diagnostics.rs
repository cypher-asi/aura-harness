//! Only static labels and server-generated values may cross this boundary.
use super::{json, private, Error, Request, Response};
use axum::http::StatusCode;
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

pub(super) fn invalid_request() -> Response {
    let mut response = private(&json!({"error":{"code":"INVALID_VM_REQUEST"}}));
    *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    response
}

impl Diagnostic {
    // Expose neither raw Boxd replies nor allocation details. Never imply
    // that it is safe to retry unless rollback was confirmed.
    pub(super) fn refusal(&self, error: Error) -> Result<Response, Error> {
        if !matches!(error, Error::Fleet) {
            return Err(error);
        }
        let code = match (self.stage, self.cleanup) {
            ("plan_validation", _) => "VM_PLAN_INVALID",
            ("plan_setup", "destroy_confirmed") => "VM_PLAN_SETUP",
            ("plan_attachment", "destroy_confirmed") => "VM_PLAN_ATTACHMENT",
            ("plan_claim", "destroy_confirmed") => "VM_PLAN_CLAIM",
            ("plan_setup" | "plan_attachment" | "plan_claim", _) => "VM_PLAN_UNCONFIRMED",
            ("model_access", _) => "VM_MODEL_DENIED",
            _ => return Err(error),
        };
        let mut response = private(&json!({"error":{"code":code}}));
        *response.status_mut() = StatusCode::FORBIDDEN;
        Ok(response)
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
            Request::Model { .. } => "model",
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
