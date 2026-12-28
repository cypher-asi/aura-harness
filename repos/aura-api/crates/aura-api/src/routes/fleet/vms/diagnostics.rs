//! Only static labels and server-generated values may cross this boundary.
use super::explain::explain;
use super::{json, private, Error, Request, Response};
use axum::http::StatusCode;
use std::time::Instant;

pub(super) struct Diagnostic {
    pub(super) stage: &'static str,
    pub(super) operation: Option<&'static str>,
    /// The exit status of the guest command `operation` ran, when that is
    /// what failed: a number, never its output.
    pub(super) exit_code: Option<i32>,
    pub(super) cleanup: &'static str,
    /// The machine the request was about, once known: a server-made name,
    /// shown in the refusal's `message` (`explain`).
    pub(super) vm: Option<String>,
}

impl Default for Diagnostic {
    fn default() -> Self {
        Self {
            stage: "freshness",
            operation: None,
            exit_code: None,
            cleanup: "none",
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
    /// Only these stable categories cross the wire. Keep provider errors,
    /// internal operation names and command exit statuses in server logs.
    fn model_reason(&self) -> Option<&'static str> {
        match self.stage {
            "model_access" => Some("allocation"),
            "model_readiness" => Some("not_running"),
            "model_node" => Some("node_unsupported"),
            "model_gateway" => Some("gateway"),
            "model_plan" => Some(match self.operation {
                Some("revision" | "legacy_revision") => "revision_changed",
                Some("gateway_sign" | "legacy_gateway") => "gateway",
                Some("node_probe") => "node_probe",
                Some("stage_secret" | "switch_plan" | "remove_old") => "plan_switch",
                Some("node_exec" | "node_exit" | "node_ack") => "node_update",
                Some("grant_access" | "activate") => "grant_activation",
                Some("confirm") => "confirmation",
                _ => "plan",
            }),
            _ => None,
        }
    }

    // Expose neither raw Boxd replies nor allocation details. Never imply
    // that it is safe to retry unless rollback was confirmed.
    pub(super) fn refusal(&self, error: Error, request_id: Option<&str>) -> Response {
        if !matches!(error, Error::Fleet) {
            return error.response(request_id);
        }
        let model_reason = self.model_reason();
        let code = match (self.stage, self.cleanup) {
            ("github_link_missing" | "writer_denied", _) => "VM_ACCESS_DENIED",
            ("github_configuration" | "writer_lookup", _) => "VM_ACCESS_UNAVAILABLE",
            ("owner_mismatch" | "name_mismatch" | "slot_validation", _) => "VM_REQUEST_INVALID",
            ("digest_mismatch", _) => "VM_RELEASE_CHANGED",
            ("capacity", _) => "VM_CAPACITY_EXHAUSTED",
            ("namesake_exists" | "reservation_occupied" | "member_placed", _) => "VM_SLOT_OCCUPIED",
            ("namesake_lookup", _) => "VM_STATUS_UNAVAILABLE",
            ("plan_validation", _) => "VM_PLAN_INVALID",
            ("plan_setup", "destroy_confirmed") => "VM_PLAN_SETUP",
            ("plan_attachment", "destroy_confirmed") => "VM_PLAN_ATTACHMENT",
            ("plan_claim", "destroy_confirmed") => "VM_PLAN_CLAIM",
            ("plan_setup" | "plan_attachment" | "plan_claim", _) => "VM_PLAN_UNCONFIRMED",
            _ if model_reason.is_some() => "VM_MODEL_DENIED",
            ("claim", "destroy_confirmed") => "VM_CLAIM_FAILED",
            (_, "destroy_confirmed") => "VM_START_FAILED",
            (_, "none") => "FLEET_REFUSED",
            _ => "VM_START_UNCONFIRMED",
        };
        let explained = explain(self.stage, self.cleanup, self.vm.as_deref());
        if code == "FLEET_REFUSED" && explained.is_none() {
            return error.response(request_id);
        }
        let mut body = refusal_body(code, explained, request_id);
        if let Some(reason) = model_reason {
            body["error"]["model_reason"] = json!(reason);
        }
        let mut response = private(&body);
        *response.status_mut() = StatusCode::FORBIDDEN;
        response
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
        return json!({"error":{"code":code,"request_id":request_id}});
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
        use ring::rand::{SecureRandom, SystemRandom};
        let action = match request {
            Request::Diagnose {} => "diagnose",
            Request::Select { .. } => "select",
            Request::Bootstrap(_) => "bootstrap",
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
        // `protocol` 0: the old path. B9 waits until no launch arrives here.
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

    pub(super) fn finish(&self, diagnostic: &Diagnostic, refused: bool) {
        let action = self.action;
        let request_id = self.id.as_deref();
        let duration_ms = self.started.elapsed().as_millis();
        let Diagnostic { stage, cleanup, .. } = diagnostic;
        if refused {
            tracing::warn!(target: "aura_api::routes::fleet::vms", parent: None, action, request_id, outcome="refused", stage, operation=diagnostic.operation, exit_code=diagnostic.exit_code, duration_ms, cleanup, "cloud_vm");
        } else {
            tracing::info!(target: "aura_api::routes::fleet::vms", parent: None, action, request_id, outcome="success", duration_ms, cleanup, "cloud_vm");
        }
    }
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Comparison {
    Match,
    Mismatch,
    Unknown,
}

// A snapshot, never a claim. Do not query the configured recovery tenant on
// behalf of another caller, or treat provider labels alone as an assignment.
pub(super) async fn compare(
    hubs: &super::CloudHubs,
    tenant: aura_db::Tenant,
    account: super::Account,
) -> serde_json::Value {
    // Storage and provider failures are indistinguishable from missing proof.
    let state = comparison(hubs, tenant, account)
        .await
        .unwrap_or(Comparison::Unknown);
    json!({"comparison":state})
}

async fn comparison(
    hubs: &super::CloudHubs,
    tenant: aura_db::Tenant,
    account: super::Account,
) -> Result<Comparison, Error> {
    let account = account.reserved(hubs, tenant).await?;
    check_snapshot(hubs, tenant, &account).await
}

pub(super) async fn check_snapshot(
    hubs: &super::CloudHubs,
    tenant: aura_db::Tenant,
    account: &super::Account,
) -> Result<Comparison, Error> {
    let generation = account.generation.as_ref().ok_or(Error::Fleet)?;
    if !crate::config::is_sha256(generation) {
        return Err(Error::Fleet);
    }
    let (vm, instance) = hubs
        .boxd
        .runner_instance(&account.name)
        .await
        .map_err(|_| Error::Fleet)?;
    let original = super::recovery::original(hubs, tenant, &account.name, generation).await;
    if !hubs
        .makings
        .account_vm(tenant)
        .await?
        .is_some_and(|(name, current)| name == account.name && current == *generation)
        || account.verify(&vm).is_err()
    {
        return Ok(Comparison::Mismatch);
    }
    let original = original?;
    if original
        .slot
        .labels
        .get("aura.install")
        .is_none_or(String::is_empty)
        || instance.trim().is_empty()
    {
        return Err(Error::Fleet);
    }
    if instance != original.instance || super::verify(&vm, &original.slot).is_err() {
        return Ok(Comparison::Mismatch);
    }
    Ok(Comparison::Match)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn body(stage: &'static str, operation: Option<&'static str>) -> serde_json::Value {
        let diagnostic = Diagnostic {
            stage,
            operation,
            exit_code: Some(12345),
            ..Diagnostic::default()
        };
        let response = diagnostic.refusal(Error::Fleet, Some("request-id"));
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let bytes = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn model_reasons_are_allowlisted_and_preserve_the_existing_wire_fields() {
        for (stage, operation, reason) in [
            ("model_access", None, "allocation"),
            ("model_readiness", None, "not_running"),
            ("model_node", Some("node_probe"), "node_unsupported"),
            ("model_gateway", None, "gateway"),
            ("model_plan", Some("revision"), "revision_changed"),
            ("model_plan", Some("legacy_revision"), "revision_changed"),
            ("model_plan", Some("gateway_sign"), "gateway"),
            ("model_plan", Some("legacy_gateway"), "gateway"),
            ("model_plan", Some("node_probe"), "node_probe"),
            ("model_plan", Some("stage_secret"), "plan_switch"),
            ("model_plan", Some("switch_plan"), "plan_switch"),
            ("model_plan", Some("remove_old"), "plan_switch"),
            ("model_plan", Some("node_exec"), "node_update"),
            ("model_plan", Some("node_exit"), "node_update"),
            ("model_plan", Some("node_ack"), "node_update"),
            ("model_plan", Some("grant_access"), "grant_activation"),
            ("model_plan", Some("activate"), "grant_activation"),
            ("model_plan", Some("confirm"), "confirmation"),
            ("model_plan", Some("unknown-internal-operation"), "plan"),
            ("model_plan", None, "plan"),
        ] {
            let mut actual = body(stage, operation).await;
            assert_eq!(actual["error"]["code"], "VM_MODEL_DENIED");
            assert_eq!(actual["error"]["launch_code"], "MODEL_ACCESS");
            assert_eq!(actual["error"]["model_reason"], reason);
            actual["error"]
                .as_object_mut()
                .unwrap()
                .remove("model_reason");
            let original = refusal_body(
                "VM_MODEL_DENIED",
                explain(stage, "none", None),
                Some("request-id"),
            );
            assert_eq!(actual, original);
        }
    }

    #[tokio::test]
    async fn non_model_refusals_never_expose_a_model_reason() {
        let actual = body("plan_validation", Some("revision")).await;
        let original = refusal_body(
            "VM_PLAN_INVALID",
            explain("plan_validation", "none", None),
            Some("request-id"),
        );
        assert_eq!(actual, original);
    }
}
