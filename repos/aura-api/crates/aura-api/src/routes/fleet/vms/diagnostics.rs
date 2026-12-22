//! Only static labels and server-generated values may cross this boundary.
use super::explain::{explain, Refused};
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
    fn refused(&self) -> Refused<'_> {
        Refused {
            stage: self.stage,
            operation: self.operation,
            exit_code: self.exit_code,
            cleanup: self.cleanup,
            vm: self.vm.as_deref(),
        }
    }

    // Expose neither raw Boxd replies nor allocation details. Never imply
    // that it is safe to retry unless rollback was confirmed.
    pub(super) fn refusal(
        &self,
        error: Error,
        request_id: Option<&str>,
    ) -> Result<Response, Error> {
        if !matches!(error, Error::Fleet) {
            return Err(error);
        }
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
            (
                "model_access" | "model_plan" | "model_node" | "model_gateway" | "model_readiness",
                _,
            ) => "VM_MODEL_DENIED",
            ("claim", "destroy_confirmed") => "VM_CLAIM_FAILED",
            (_, "destroy_confirmed") => "VM_START_FAILED",
            (_, "none") => "FLEET_REFUSED",
            _ => "VM_START_UNCONFIRMED",
        };
        let explained = explain(self.refused());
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

    pub(super) fn finish(self, diagnostic: &Diagnostic, refused: bool) {
        let action = self.action;
        let request_id = self.id.as_deref();
        let duration_ms = self.started.elapsed().as_millis();
        let Diagnostic { stage, cleanup, .. } = diagnostic;
        if refused {
            // Who stopped it, as the refusal's body says: the log and the
            // message the user quotes name the same party.
            let party = explain(diagnostic.refused()).map(|failure| failure.party().as_str());
            tracing::warn!(target: "aura_api::routes::fleet::vms", parent: None, action, request_id, outcome="refused", stage, operation=diagnostic.operation, exit_code=diagnostic.exit_code, party, duration_ms, cleanup, "cloud_vm");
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
