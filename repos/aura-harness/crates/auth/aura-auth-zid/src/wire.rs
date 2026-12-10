//! zauth's request and response bodies, and its errors as Aura shows
//! them.

use aura_core_auth::AuthError;
use serde::{Deserialize, Serialize};
use tracing::warn;

/// Longest zauth message passed on, in characters.
const MESSAGE_MAX_CHARS: usize = 120;

/// `POST /v1/auth/login/email/init`
#[derive(Serialize)]
pub(crate) struct LoginInit<'a> {
    pub(crate) email: &'a str,
    /// base64 of opaque-ke's `CredentialRequest`
    pub(crate) credential_request: String,
}

#[derive(Deserialize)]
pub(crate) struct LoginInitAnswer {
    pub(crate) login_state_id: String,
    /// base64 of the `serde_json` of a `CredentialResponse`
    pub(crate) credential_response: String,
}

/// `POST /v1/auth/login/email/finish`
#[derive(Serialize)]
pub(crate) struct LoginFinish<'a> {
    pub(crate) login_state_id: &'a str,
    /// base64 of opaque-ke's `CredentialFinalization`
    pub(crate) credential_finalization: String,
}

#[derive(Deserialize)]
pub(crate) struct LoginAnswer {
    pub(crate) access_token: String,
    pub(crate) refresh_token: String,
    pub(crate) session_id: String,
    pub(crate) machine_id: String,
    /// RFC 3339
    pub(crate) expires_at: String,
}

/// `POST /v1/auth/refresh`
#[derive(Serialize)]
pub(crate) struct Refresh<'a> {
    pub(crate) refresh_token: &'a str,
    pub(crate) session_id: &'a str,
    pub(crate) machine_id: &'a str,
}

#[derive(Deserialize)]
pub(crate) struct RefreshAnswer {
    pub(crate) access_token: String,
    pub(crate) refresh_token: String,
    /// RFC 3339
    pub(crate) expires_at: String,
}

/// `POST /v1/session/revoke`
#[derive(Serialize)]
pub(crate) struct Revoke<'a> {
    pub(crate) session_id: &'a str,
}

#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Deserialize)]
struct ErrorDetail {
    #[serde(default)]
    code: String,
    #[serde(default)]
    message: String,
}

/// Which call failed, which decides what its refusal means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Call {
    Login,
    Refresh,
    Revoke,
}

/// What zauth's failed answer of `status` with `body` means for `call`.
/// Logs the status and code only, never the body.
pub(crate) fn failure(call: Call, status: u16, body: &[u8]) -> AuthError {
    let detail = serde_json::from_slice::<ErrorBody>(body)
        .ok()
        .map(|b| b.error);
    let code = detail.as_ref().map(|d| d.code.clone()).unwrap_or_default();
    warn!(?call, status, %code, "zID refused a request");
    if status == 429 || status >= 500 {
        return AuthError::Unavailable(format!(
            "The zID sign-in service is unavailable (status {status}); retry later"
        ));
    }
    match (call, status) {
        (Call::Login, 401) => crate::opaque::refused(),
        (Call::Refresh, 400 | 401 | 403 | 404) => AuthError::ReauthRequired(
            "Your zID sign-in ended; sign in again with `aura login` or /login".into(),
        ),
        _ => AuthError::Rejected {
            status,
            code,
            message: detail.map(|d| shown(&d.message)).unwrap_or_default(),
        },
    }
}

/// zauth's `message` as shown: scrubbed, one line, cut short.
fn shown(message: &str) -> String {
    let scrubbed = aura_auth_kit::redact_error(message);
    let line: String = scrubbed.chars().filter(|c| !c.is_control()).collect();
    if line.chars().count() <= MESSAGE_MAX_CHARS {
        return line;
    }
    let short: String = line.chars().take(MESSAGE_MAX_CHARS).collect();
    format!("{short}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(code: &str, message: &str) -> Vec<u8> {
        serde_json::json!({ "error": { "code": code, "message": message } })
            .to_string()
            .into_bytes()
    }

    #[test]
    fn refusals_read_by_call_and_status() {
        let login = failure(Call::Login, 401, &body("UNAUTHORIZED", "x"));
        assert!(matches!(login, AuthError::Rejected { status: 401, .. }));
        assert!(login.to_string().contains("not accepted"), "{login}");
        for status in [400, 401, 403, 404] {
            assert!(matches!(
                failure(Call::Refresh, status, b""),
                AuthError::ReauthRequired(_)
            ));
        }
        for call in [Call::Login, Call::Refresh, Call::Revoke] {
            for status in [429, 500, 503] {
                assert!(matches!(
                    failure(call, status, b""),
                    AuthError::Unavailable(_)
                ));
            }
        }
    }

    #[test]
    fn other_refusals_carry_zauths_code_and_a_short_message() {
        let long = "m".repeat(500);
        let AuthError::Rejected {
            status,
            code,
            message,
        } = failure(Call::Login, 400, &body("INVALID_REQUEST", &long))
        else {
            panic!("not a rejection");
        };
        assert_eq!((status, code.as_str()), (400, "INVALID_REQUEST"));
        assert!(
            message.chars().count() <= MESSAGE_MAX_CHARS + 1,
            "{message}"
        );
    }

    #[test]
    fn an_unreadable_body_is_a_bare_rejection() {
        let error = failure(Call::Revoke, 400, b"<html>");
        assert!(matches!(
            error,
            AuthError::Rejected { status: 400, ref code, ref message } if code.is_empty() && message.is_empty()
        ));
    }
}
