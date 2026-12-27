//! Only local guidance is displayed. The desktop creates the trace before
//! sending so even a proxy error or pre-diagnostics fleet has a reference.
use super::{CloudError, ManagedProvider};
use crate::managed::MAX_REFUSAL_BYTES;
use reqwest::Response;
use serde::Deserialize;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Envelope {
    Error {
        code: String,
        reason: Option<String>,
    },
}

fn fleet(reason: Option<&str>) -> &'static str {
    match reason {
        Some("request") => "Aura API rejected the request format. Check the desktop version, repository and target branch.",
        Some("session") => "Aura API requires a ZID session. Sign in again with /login.",
        Some("github_config") => "Aura API cannot use its GitHub integration. Ask the operator to check GitHub App configuration.",
        Some("account") => "Aura API could not resolve the account. Check the signed-in ZID account.",
        Some("github_link") => "Aura API requires a linked GitHub account. Check your GitHub connection in Aura.",
        Some("grant_missing") => "Aura fleet enrollment: no enabled runner grant matched this account and linked GitHub user. Verify the GitHub link and ask the operator to check tenant grants.",
        Some("grant_conflict") => "Aura fleet enrollment: enabled grants disagree on the release. Ask the operator to align their pins.",
        Some("pool_missing") => "Aura API enrollment: no runner pool configured. Ask the operator to configure the pool or static roster.",
        Some("roster_invalid") => "Aura API enrollment: invalid static roster. Ask the operator to validate slot names and labels.",
        Some("roster_missing") => "Aura API enrollment: no static slots for this account. Check the account and ask the operator to review the roster.",
        Some("channel_disabled") => "Aura fleet release: the approved channel is disabled. Ask the operator to review the grant pin and channel status.",
        Some("release_receipt") => "Aura fleet release: could not verify the pinned build. Ask the operator to check receipt storage and the approved digest.",
        Some("capture_mismatch") => "Aura fleet release: grant snapshot differs from the approved build capture. Ask the operator to reconcile the pins.",
        Some("snapshot_check") => "Aura API could not check the Boxd snapshot. Ask the operator to inspect snapshot access and any reservation before retrying.",
        Some("snapshot_not_ready") => "Aura API could not verify Boxd restore readiness. Ask the operator to check the first capture and any allocated VM before retrying.",
        Some("boxd_permission") => "Boxd denied a runner provisioning operation. Ask the operator to check fleet service permissions and reservation state before retrying.",
        Some("enrollment") => "Aura fleet could not verify runner enrollment. Ask the operator to check the roster or runner pool configuration.",
        Some("binding") => "Aura fleet could not verify the runner binding. Check enrollment for this repository and target branch.",
        Some("capacity") => "Aura fleet found no eligible runner slot. Ask the operator to check granted capacity for this repository and branch.",
        Some("release") => "Aura fleet could not verify the runner release. Ask the operator to check the pinned build and snapshot.",
        Some("github_access") => "Aura API could not verify GitHub access. Check the GitHub App installation and repository permissions.",
        Some("partial_allocation") => "Aura fleet has a bound runner grant but boxd reports no VM. Do not retry. Ask the operator to reconcile the reservation and VM history.",
        Some("allocation") => "Aura fleet could not confirm allocation. Ask the operator to inspect the reservation and boxd VM before another switch.",
        Some("instance") => "Aura fleet could not verify the boxd instance. Ask the operator to check its state and deployment binding.",
        Some("receipt") => "Aura fleet could not verify the installation receipt. Ask the operator to check the installed runner and process identity.",
        Some("startup") => "Aura runner startup did not complete. Ask the operator to check node readiness and repository checkout.",
        Some("node_transport") => "Runner response unconfirmed. Check Boxd connectivity and the Git lease before retrying.",
        Some("node_access") => "The node rejected fleet access. Check its claim and credential renewal.",
        Some("node_conflict") => "The node reported a conflict (409). Check the current runner and Git lease before retrying.",
        Some("stage_occupied") => "A queue already exists on this candidate. Inspect its lease and journal; do not overwrite it.",
        Some("stage_journal") => "The node refused the journal. Drain running work and push pending branches to origin.",
        Some("stage_destination") => "The node rejected the checkout. Verify origin, repository identity and target.",
        Some("node_limit") => "The runner request or response exceeded a size limit. Check the journal size; do not discard pending entries.",
        Some("node_failure") => "Runner operation failed on the node. Check node logs and GitHub access before retrying.",
        Some("dispatch") => "Aura fleet could not verify the runner response. Ask the operator to check node connectivity and build compatibility.",
        Some("lease") => "Aura fleet could not confirm queue ownership. Check the current Git lease and queue owner before switching.",
        Some("rotation") => "Aura fleet could not refresh runner access. Check GitHub access and the runner installation with the operator.",
        _ => "Aura API returned FLEET_REFUSED without a recognized check. Ask the fleet operator to inspect the request before another switch.",
    }
}

fn advice(status: u16, error: Option<&Envelope>) -> &'static str {
    let (code, reason) = match error {
        Some(Envelope::Error { code, reason }) => (code.as_str(), reason.as_deref()),
        None => ("", None),
    };
    match (status, code) {
        (403, "INSUFFICIENT_SCOPE") => "INSUFFICIENT_SCOPE. Select Cloud again on a signed-in device to refresh the hub’s access.",
        (401, "HUB_GRANT_NOT_LIVE") => "HUB_GRANT_NOT_LIVE. Check whether the cloud hub grant expired or was revoked before renewing access.",
        (401, "HUB_UNAUTHORIZED") => "HUB_UNAUTHORIZED. Verify the current hub key, registration and clock.",
        (409, "CLOUD_ORG_SHARED") => "CLOUD_ORG_SHARED. Check that the cloud hub has a private machine.",
        (409, "COORDINATOR_REFUSED") => "COORDINATOR_REFUSED. Verify that the registered cloud hub is active, awake and authorized.",
        (403, "FLEET_REFUSED") => fleet(reason),
        (401, "FRESH_SIGN_IN_REQUIRED") => "ZID: FRESH_SIGN_IN_REQUIRED. Use /login for ZID, then switch within 10 minutes.",
        (401, "UNAUTHORIZED") => "ZID: UNAUTHORIZED. Check your account and sign in again with /login.",
        (503, "AUTH_UNAVAILABLE") => "Aura API: AUTH_UNAVAILABLE. Check ZID service availability.",
        (503, "CLOUD_HUBS_UNAVAILABLE") => "Aura API: CLOUD_HUBS_UNAVAILABLE. Ask the operator to check cloud configuration.",
        (503, "HUB_RELEASE_UNAVAILABLE") => "Aura API: HUB_RELEASE_UNAVAILABLE. Ask the operator to check the published runner build.",
        (503, "DATABASE_UNAVAILABLE") => "Aura API: DATABASE_UNAVAILABLE. Ask the operator to check database connectivity.",
        (500, "DATABASE_ERROR") => "Aura API: DATABASE_ERROR. Ask the operator to inspect the database failure.",
        _ => "Received an unrecognized runner response on the Aura API route. Share this reference with support and check queue ownership before another switch.",
    }
}

pub(super) fn failure(
    trace: Uuid,
    operation: &str,
    status: Option<u16>,
    advice: &'static str,
) -> CloudError {
    let response = status.map_or_else(|| "no response".into(), |code| format!("HTTP {code}"));
    CloudError::ManagedRunner(format!(
        "Managed runner {operation} ({response}): {advice} Trace: {}",
        trace.simple()
    ))
}

pub(super) fn invalid_stage(trace: Uuid) -> CloudError {
    failure(trace, "stage", Some(200), "Could not verify the managed runner staging acknowledgement. Check the Git queue owner and compare the staged queue with the local journal before another switch.")
}

pub(super) fn invalid(trace: Uuid, operation: &str) -> CloudError {
    failure(trace, operation, Some(200), "Aura API returned an unverifiable runner, queue or lease. Check the current Git owner and share this reference with support.")
}

impl ManagedProvider {
    pub(super) async fn candidate_refusal(
        &self,
        response: Response,
        trace: Uuid,
        operation: &str,
    ) -> CloudError {
        let status = response.status().as_u16();
        let error = if matches!(status, 401 | 403 | 409 | 500 | 503) {
            self.read_json::<Envelope>("refusal", response, MAX_REFUSAL_BYTES)
                .await
                .ok()
        } else {
            None
        };
        failure(
            trace,
            operation,
            Some(status),
            advice(status, error.as_ref()),
        )
    }
}
