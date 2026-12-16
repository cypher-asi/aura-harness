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
            ("github_link_missing" | "writer_denied", _) => "VM_ACCESS_DENIED",
            ("github_configuration" | "writer_lookup", _) => "VM_ACCESS_UNAVAILABLE",
            ("owner_mismatch" | "name_mismatch" | "slot_validation", _) => "VM_REQUEST_INVALID",
            ("digest_mismatch", _) => "VM_RELEASE_CHANGED",
            ("capacity", _) => "VM_CAPACITY_EXHAUSTED",
            ("namesake_exists" | "reservation_occupied", _) => "VM_SLOT_OCCUPIED",
            ("namesake_lookup", _) => "VM_STATUS_UNAVAILABLE",
            ("plan_validation", _) => "VM_PLAN_INVALID",
            ("plan_setup", "destroy_confirmed") => "VM_PLAN_SETUP",
            ("plan_attachment", "destroy_confirmed") => "VM_PLAN_ATTACHMENT",
            ("plan_claim", "destroy_confirmed") => "VM_PLAN_CLAIM",
            ("plan_setup" | "plan_attachment" | "plan_claim", _) => "VM_PLAN_UNCONFIRMED",
            ("model_access", _) => "VM_MODEL_DENIED",
            ("claim", "destroy_confirmed") => "VM_CLAIM_FAILED",
            (_, "destroy_confirmed") => "VM_START_FAILED",
            (_, "none") => return Err(error),
            _ => "VM_START_UNCONFIRMED",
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
