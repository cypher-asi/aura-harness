//! Only static labels and server-generated values may cross this boundary.
use super::explain::explain;
use super::{json, private, Error, Request, Response};
use aura_launch::wire::{messages, Phase};
use axum::http::StatusCode;
use std::time::Instant;

pub(super) struct Diagnostic {
    pub(super) stage: &'static str,
    /// The machine the request was about, once known: a server-made name,
    /// shown in the refusal's `message` (`explain`).
    pub(super) vm: Option<String>,
}

impl Default for Diagnostic {
    fn default() -> Self {
        Self {
            stage: "freshness",
            vm: None,
        }
    }
}

pub(super) fn invalid_request() -> Response {
    let mut response = private(&json!({"error":{"code":"INVALID_VM_REQUEST"}}));
    *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    response
}

impl Diagnostic {
    // Expose neither raw Boxd replies nor allocation details.
    pub(super) fn refusal(
        &self,
        error: Error,
        request_id: Option<&str>,
    ) -> Result<Response, Error> {
        if !matches!(error, Error::Fleet) {
            return Err(error);
        }
        let code = match self.stage {
            "github_link_missing" | "writer_denied" => "VM_ACCESS_DENIED",
            "github_configuration" | "writer_lookup" => "VM_ACCESS_UNAVAILABLE",
            "reservation_occupied" => "VM_SLOT_OCCUPIED",
            "model_access" => "VM_MODEL_DENIED",
            _ => "FLEET_REFUSED",
        };
        let explained = explain(self.stage, self.vm.as_deref());
        if code == "FLEET_REFUSED" && explained.is_none() {
            return Err(error);
        }
        let mut response = private(&refusal_body(code, explained, request_id));
        *response.status_mut() = StatusCode::FORBIDDEN;
        Ok(response)
    }
}

/// The old body, `{"error":{"code"}}`, with the launch failure's fields
/// beside the old code when the stage has one. Old clients read only
/// `code`; newer ones show `message`.
fn refusal_body(
    code: &str,
    explained: Option<aura_launch::wire::LaunchFailure>,
    request_id: Option<&str>,
) -> serde_json::Value {
    let Some(mut failure) = explained else {
        return json!({"error":{"code":code}});
    };
    failure.request_id = request_id.map(Into::into);
    let launch_code = failure.code.to_string();
    let mut body = json!({ "error": failure });
    body["error"]["code"] = json!(code);
    body["error"]["launch_code"] = json!(launch_code);
    body
}

pub(super) struct RequestLog {
    action: &'static str,
    id: Option<String>,
    started: Instant,
}

impl RequestLog {
    pub(super) fn start(request: &Request) -> Self {
        Self::named(match request {
            Request::Diagnose(_) => "diagnose",
            Request::Select(_) => "select",
            Request::Bootstrap(_) => "bootstrap",
            Request::Model { .. } => "model",
            Request::List { .. } => "list",
            Request::Get { .. } => "get",
            Request::Cancel(_) => "cancel",
            Request::Destroy { .. } => "destroy",
            Request::Hibernate { .. } => "hibernate",
            Request::Wake { .. } => "wake",
        })
    }

    pub(super) fn named(action: &'static str) -> Self {
        use ring::rand::{SecureRandom, SystemRandom};
        // Never inherit request fields or trust a client correlation header.
        let mut bytes = [0; 16];
        let id = SystemRandom::new()
            .fill(&mut bytes)
            .ok()
            .map(|()| hex::encode(bytes));
        let request_id = id.as_deref();
        // `protocol` 0: a request on the old path, not `/v1/cloud/launches`.
        tracing::info!(target: "aura_api::routes::fleet::vms", parent: None, action, request_id, protocol = 0, outcome="started", "cloud_vm");
        Self {
            action,
            id,
            started: Instant::now(),
        }
    }

    pub(super) fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    /// The answer to an action of the retired one-request launch path:
    /// 410 `UPDATE_APP`, so an old client tells its user to update.
    pub(super) fn retired(self) -> Response {
        let action = self.action;
        let request_id = self.id.as_deref();
        let duration_ms = self.started.elapsed().as_millis();
        tracing::info!(target: "aura_api::routes::fleet::vms", parent: None, action, request_id, protocol = 0, outcome="retired", duration_ms, "cloud_vm");
        let mut failure = messages::update_app(Phase::Reserve);
        failure.request_id = self.id.map(Into::into);
        let mut response = private(&json!({ "error": failure }));
        *response.status_mut() =
            StatusCode::from_u16(failure.http_status()).unwrap_or(StatusCode::GONE);
        response
    }

    pub(super) fn finish(self, diagnostic: &Diagnostic, refused: bool) {
        let action = self.action;
        let request_id = self.id.as_deref();
        let duration_ms = self.started.elapsed().as_millis();
        let stage = diagnostic.stage;
        if refused {
            tracing::warn!(target: "aura_api::routes::fleet::vms", parent: None, action, request_id, outcome="refused", stage, duration_ms, "cloud_vm");
        } else {
            tracing::info!(target: "aura_api::routes::fleet::vms", parent: None, action, request_id, outcome="success", duration_ms, "cloud_vm");
        }
    }
}
