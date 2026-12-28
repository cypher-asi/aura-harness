//! Publication diagnostics are only returned to a verified CI identity.
//! Preserve the existing status and error body. Never include provider text,
//! VM names, release URLs, command output or Blob paths in the headers.
use super::{Error, IntoResponse, Response};
use crate::cloud_hubs::BoxdError;
use axum::http::HeaderValue;

#[derive(Debug)]
pub(super) struct Failure {
    stage: &'static str,
    reason: &'static str,
    error: Error,
}

impl Failure {
    // A failed precondition is not proof the organization is full.
    // Only after a refused staging create, check the provider's own
    // counter in the same region. Never publish customer inventory,
    // change a limit, destroy a machine or repeat a create here.
    pub(super) async fn allocation(boxd: &dyn super::Boxd, error: BoxdError) -> Self {
        let (op, reason) = classify(&error);
        let stage = match op {
            "ListOrgs" => "inventory",
            "GetVm" => "readback",
            _ => "allocate",
        };
        if op == "CreateVm" && matches!(reason, "precondition" | "capacity") {
            // A server-side diagnostic only. Never put account state in
            // the response, including the headers copied to CI logs.
            let bound = std::time::Duration::from_secs(4);
            let (inventory, credits) = tokio::join!(
                tokio::time::timeout(bound, boxd.machine_limit_reached()),
                tokio::time::timeout(bound, boxd.credits_depleted()),
            );
            let limit = inventory.ok().flatten();
            let depleted = credits.ok().flatten();
            tracing::warn!(
                op,
                reason,
                ?limit,
                ?depleted,
                "image staging create refused"
            );
            if limit == Some(true) {
                return Self::new("inventory", "capacity", Error::NoRelease);
            }
        }
        Self::provider(stage)(error)
    }

    pub(super) fn new(stage: &'static str, reason: &'static str, error: Error) -> Self {
        Self {
            stage,
            reason,
            error,
        }
    }

    pub(super) fn storage(stage: &'static str) -> impl FnOnce(Error) -> Self {
        move |error| Self::new(stage, "storage", error)
    }

    pub(super) fn provider(stage: &'static str) -> impl FnOnce(BoxdError) -> Self {
        move |error| {
            let (op, reason) = classify(&error);
            tracing::warn!(op, reason, stage, "image staging provider refused");
            // Preserve the existing distinction between an unsafe allocation
            // receipt (403) and an unavailable release (503).
            let source = if reason == "receipt" {
                Error::Fleet
            } else {
                Error::NoRelease
            };
            Self::new(stage, reason, source)
        }
    }

    pub(super) fn snapshot(stage: &'static str) -> impl FnOnce(BoxdError) -> Self {
        // Snapshot readiness errors have always been 503s.
        move |error| Self::new(stage, classify(&error).1, Error::NoRelease)
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let mut response = self.error.into_response();
        response
            .headers_mut()
            .insert("x-aura-image-stage", HeaderValue::from_static(self.stage));
        response
            .headers_mut()
            .insert("x-aura-image-reason", HeaderValue::from_static(self.reason));
        response
    }
}

fn classify(error: &BoxdError) -> (&'static str, &'static str) {
    match error {
        BoxdError::PermissionDenied { op } => (op, "permission"),
        BoxdError::AlreadyExists { op } => (op, "occupied"),
        BoxdError::NotFound { op } => (op, "missing"),
        BoxdError::Unavailable { op, .. } => (op, "unavailable"),
        BoxdError::Failed { op, why } => {
            let reason = if why.contains("did not confirm a private machine") {
                "receipt"
            } else if why.contains("quota") || why.contains("ResourceExhausted") {
                "capacity"
            } else if why.contains("InvalidArgument") {
                "invalid"
            } else if why.contains("Unauthenticated") {
                "authentication"
            } else if why.contains("FailedPrecondition") {
                "precondition"
            } else {
                "failed"
            };
            (op, reason)
        }
    }
}
