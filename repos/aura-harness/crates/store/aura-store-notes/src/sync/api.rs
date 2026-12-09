//! textcat's cloud `/api/v1` contract as far as errors and limits go.
//! There is no written spec: the service's route handlers are the
//! contract, as reported by EXP194.
//!
//! Every `/api/v1` response, errors included, is `application/json` with
//! `cache-control: private, no-store`; there are no ETag, Retry-After or
//! rate-limit headers, and the server never sends 429. An error body is
//! `{code, message}`: callers match on `code`, and `message` is only text
//! for people. `conflict` and `missing_object` are per-entry results in a
//! 200, not errors. Blob PUT/GET failures are not in this format.

use super::CloudError;
use serde::Deserialize;
use std::time::Duration;

/// The most items one request may carry.
pub const MAX_ITEMS_PER_REQUEST: usize = 200;
/// The most entries one changes page holds.
pub const CHANGES_PAGE_LIMIT: usize = 1000;
/// The largest object the cloud stores (25 MiB). Sync never reads a
/// larger file: it is left alone, as textcat leaves it.
pub const MAX_OBJECT_BYTES: u64 = 26_214_400;
/// Folders sync never walks, at any depth: textcat-workspace's
/// `SKIPPED_DIRECTORIES`. Dot-folders are skipped anyway.
pub const SKIPPED_FOLDERS: &[&str] = &["node_modules", "target", ".git"];
/// How long to wait for a connection.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long one request may take.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);
/// Blob transfers run at once.
pub const PARALLEL_TRANSFERS: usize = 6;

/// An error's `code`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorCode {
    /// 400: bad JSON, path, hash, id, name, `baseVersion`, `since` or
    /// `limit`, or more than [`MAX_ITEMS_PER_REQUEST`] items
    Invalid,
    /// 401: no bearer, or ZOS refused the token
    Unauthorized,
    /// 404: the library is missing or someone else's; from
    /// download-urls, a hash is unknown or unconfirmed
    NotFound,
    /// 409: creating a library failed on every suffix up to " (50)"
    NameTaken,
    /// 413: an object is over [`MAX_OBJECT_BYTES`]
    TooLarge,
    /// 413: over the account's quota (512 MiB by default)
    QuotaExceeded,
    /// 500
    Internal,
    /// 502 or 503: ZOS answered badly or not at all
    Upstream,
    /// A code this client doesn't know, or a body that had none
    Other(String),
}

impl ErrorCode {
    /// The code `code` names.
    #[must_use]
    pub fn parse(code: &str) -> Self {
        match code {
            "invalid" => Self::Invalid,
            "unauthorized" => Self::Unauthorized,
            "not_found" => Self::NotFound,
            "name_taken" => Self::NameTaken,
            "too_large" => Self::TooLarge,
            "quota_exceeded" => Self::QuotaExceeded,
            "internal" => Self::Internal,
            "upstream" => Self::Upstream,
            other => Self::Other(other.to_owned()),
        }
    }
}

/// Which kind of route answered, since a 404 means different things.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route<'a> {
    /// A route under one library (`libraries/{id}/...`)
    Library(&'a str),
    /// `objects/download-urls`: a 404 is an unknown or unconfirmed hash
    DownloadUrls,
    /// Anything else: `me`, `web-session`, listing or creating libraries
    Account,
}

#[derive(Deserialize)]
struct ErrorBody {
    code: String,
    #[serde(default)]
    message: String,
}

impl CloudError {
    /// The error an `/api/v1` response with a non-2xx `status` and
    /// `body` stands for. The status decides the class; the body's code
    /// is kept for showing and for the 404 cases.
    #[must_use]
    pub fn from_response(route: Route<'_>, status: u16, body: &[u8]) -> Self {
        let (code, message) = match serde_json::from_slice::<ErrorBody>(body) {
            Ok(body) => (ErrorCode::parse(&body.code), body.message),
            Err(_) => (ErrorCode::Other(String::new()), String::new()),
        };
        match (status, route) {
            (401, _) => Self::SignedOut,
            (404, Route::Library(library)) => Self::LibraryGone(library.to_owned()),
            (404, Route::DownloadUrls) => Self::MissingObject(message),
            (502..=504, _) => Self::Offline(described(status, &message)),
            _ => Self::Refused {
                status,
                code,
                message,
            },
        }
    }

    /// A request that never got an answer: no connection, or it timed
    /// out.
    #[must_use]
    pub fn unreachable(why: impl std::fmt::Display) -> Self {
        Self::Offline(why.to_string())
    }
}

fn described(status: u16, message: &str) -> String {
    if message.is_empty() {
        format!("the cloud answered {status}")
    } else {
        format!("the cloud answered {status}: {message}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(code: &str) -> Vec<u8> {
        format!(r#"{{"code":"{code}","message":"text for people"}}"#).into_bytes()
    }

    fn refused(status: u16, code: ErrorCode) -> CloudError {
        CloudError::Refused {
            status,
            code,
            message: "text for people".into(),
        }
    }

    #[test]
    fn each_status_lands_in_its_class() {
        let lib = Route::Library("lib-1");
        let other = |c: &str| ErrorCode::Other(c.into());
        for (route, status, code, error) in [
            (lib, 401, "unauthorized", CloudError::SignedOut),
            (Route::Account, 401, "unauthorized", CloudError::SignedOut),
            (
                lib,
                404,
                "not_found",
                CloudError::LibraryGone("lib-1".into()),
            ),
            (
                Route::DownloadUrls,
                404,
                "not_found",
                CloudError::MissingObject("text for people".into()),
            ),
            (
                Route::Account,
                404,
                "not_found",
                refused(404, ErrorCode::NotFound),
            ),
            (lib, 400, "invalid", refused(400, ErrorCode::Invalid)),
            (
                Route::Account,
                409,
                "name_taken",
                refused(409, ErrorCode::NameTaken),
            ),
            (lib, 413, "too_large", refused(413, ErrorCode::TooLarge)),
            (
                lib,
                413,
                "quota_exceeded",
                refused(413, ErrorCode::QuotaExceeded),
            ),
            (lib, 500, "internal", refused(500, ErrorCode::Internal)),
            (lib, 418, "teapot", refused(418, other("teapot"))),
        ] {
            assert_eq!(
                CloudError::from_response(route, status, &body(code)),
                error,
                "{route:?} {status} {code}"
            );
        }
    }

    #[test]
    fn upstream_and_gateway_failures_are_offline() {
        for status in [502, 503, 504] {
            let error = CloudError::from_response(Route::Account, status, &body("upstream"));
            assert!(matches!(error, CloudError::Offline(_)), "{status}");
            assert!(error.ends_pass());
        }
        assert!(CloudError::unreachable("timed out").ends_pass());
    }

    #[test]
    fn a_body_out_of_format_still_classifies_by_status() {
        let lib = Route::Library("l");
        assert_eq!(
            CloudError::from_response(lib, 401, b"<html>"),
            CloudError::SignedOut
        );
        assert_eq!(
            CloudError::from_response(lib, 500, b""),
            CloudError::Refused {
                status: 500,
                code: ErrorCode::Other(String::new()),
                message: String::new(),
            }
        );
    }
}
