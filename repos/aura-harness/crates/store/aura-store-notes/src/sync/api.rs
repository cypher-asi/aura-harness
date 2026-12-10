//! aura-api's notes contract as far as errors and limits go
//! (`repos/aura-api/README.md`, "Notes").
//!
//! An error body is `{"error":{"code","message"}}`: callers match on
//! `code`, and `message` is only text for people. `conflict` and
//! `missing_object` are per-entry results of a commit's 200, not errors.
//! Every answer is `Cache-Control: no-store`.

use super::CloudError;
use serde::Deserialize;
use std::time::Duration;

/// The most items one request may carry (commit entries, hashes).
pub const MAX_ITEMS_PER_REQUEST: usize = 200;
/// The most entries one changes page holds.
pub const CHANGES_PAGE_LIMIT: usize = 1000;
/// The largest file synced: aura-api's file limit as a Vercel Function
/// (4 MiB), whose request bodies stop at 4.5 MB.
pub const MAX_OBJECT_BYTES: u64 = 4 * 1024 * 1024;
/// How long to wait for a connection.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long one request may take: aura-api answers within 60 s.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
/// Object transfers run at once.
pub const PARALLEL_TRANSFERS: usize = 6;

/// An error's `code`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorCode {
    /// 400 `INVALID_REQUEST`: a bad id, name, path, hash or body, or more
    /// than [`MAX_ITEMS_PER_REQUEST`] items
    Invalid,
    /// 400 `HASH_MISMATCH`: the bytes sent don't hash to their name
    HashMismatch,
    /// 401 `UNAUTHORIZED`: no bearer, or zauth refused it
    Unauthorized,
    /// 404 `NOT_FOUND`
    NotFound,
    /// 413 `TOO_LARGE`: over the host's file limit
    TooLarge,
    /// 413 `QUOTA_EXCEEDED`: over the 512 MiB each user may keep
    QuotaExceeded,
    /// 500 `DATABASE_ERROR`
    DatabaseError,
    /// 502 `BLOB_ERROR`
    BlobError,
    /// A code this client doesn't know, or a body that had none
    Other(String),
}

impl ErrorCode {
    /// The code `code` names.
    #[must_use]
    pub fn parse(code: &str) -> Self {
        match code {
            "INVALID_REQUEST" => Self::Invalid,
            "HASH_MISMATCH" => Self::HashMismatch,
            "UNAUTHORIZED" => Self::Unauthorized,
            "NOT_FOUND" => Self::NotFound,
            "TOO_LARGE" => Self::TooLarge,
            "QUOTA_EXCEEDED" => Self::QuotaExceeded,
            "DATABASE_ERROR" => Self::DatabaseError,
            "BLOB_ERROR" => Self::BlobError,
            other => Self::Other(other.to_owned()),
        }
    }
}

/// Which kind of route answered, since a 404 means different things.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route<'a> {
    /// A route under one library (`libraries/{id}/...`): a 404 is the
    /// library gone, or someone else's
    Library(&'a str),
    /// `GET objects/{sha256}`: a 404 is contents not kept
    Object,
    /// Anything else: listing or making libraries, which objects are
    /// missing, keeping one
    Account,
}

#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Deserialize)]
struct ErrorDetail {
    code: String,
    #[serde(default)]
    message: String,
}

impl CloudError {
    /// The error a response with a non-2xx `status` and `body` stands
    /// for. The status decides the class; the body's code is kept for
    /// showing and for the 404 cases.
    #[must_use]
    pub fn from_response(route: Route<'_>, status: u16, body: &[u8]) -> Self {
        let (code, message) = match serde_json::from_slice::<ErrorBody>(body) {
            Ok(body) => (ErrorCode::parse(&body.error.code), body.error.message),
            Err(_) => (ErrorCode::Other(String::new()), String::new()),
        };
        match (status, route) {
            (401, _) => Self::SignedOut,
            (404, Route::Library(library)) => Self::LibraryGone(library.to_owned()),
            (404, Route::Object) => Self::MissingObject(message),
            // A timeout, zauth or the database out of reach, Blob not set
            // up, or Vercel's gateway: the next pass may find it back.
            (408 | 502..=504, _) => Self::Offline(described(status, &message)),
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
        format!("aura-api answered {status}")
    } else {
        format!("aura-api answered {status}: {message}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(code: &str) -> Vec<u8> {
        format!(r#"{{"error":{{"code":"{code}","message":"text for people"}}}}"#).into_bytes()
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
            (lib, 401, "UNAUTHORIZED", CloudError::SignedOut),
            (Route::Account, 401, "UNAUTHORIZED", CloudError::SignedOut),
            (
                lib,
                404,
                "NOT_FOUND",
                CloudError::LibraryGone("lib-1".into()),
            ),
            (
                Route::Object,
                404,
                "NOT_FOUND",
                CloudError::MissingObject("text for people".into()),
            ),
            (
                Route::Account,
                404,
                "NOT_FOUND",
                refused(404, ErrorCode::NotFound),
            ),
            (lib, 400, "INVALID_REQUEST", refused(400, ErrorCode::Invalid)),
            (
                Route::Account,
                400,
                "HASH_MISMATCH",
                refused(400, ErrorCode::HashMismatch),
            ),
            (lib, 413, "TOO_LARGE", refused(413, ErrorCode::TooLarge)),
            (
                lib,
                413,
                "QUOTA_EXCEEDED",
                refused(413, ErrorCode::QuotaExceeded),
            ),
            (
                lib,
                500,
                "DATABASE_ERROR",
                refused(500, ErrorCode::DatabaseError),
            ),
            (lib, 418, "TEAPOT", refused(418, other("TEAPOT"))),
        ] {
            assert_eq!(
                CloudError::from_response(route, status, &body(code)),
                error,
                "{route:?} {status} {code}"
            );
        }
    }

    #[test]
    fn timeouts_outages_and_gateway_failures_are_offline() {
        for (status, code) in [
            (408, "TIMEOUT"),
            (502, "BLOB_ERROR"),
            (503, "AUTH_UNAVAILABLE"),
            (503, "DATABASE_UNAVAILABLE"),
            (503, "NOTES_UNAVAILABLE"),
            (504, "BLOB_TIMEOUT"),
        ] {
            let error = CloudError::from_response(Route::Account, status, &body(code));
            assert!(matches!(error, CloudError::Offline(_)), "{status} {code}");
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
