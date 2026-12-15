//! zauth's request and response bodies, and its errors as Aura shows
//! them.

use aura_core_auth::AuthError;
use serde::{Deserialize, Serialize};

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

// zauth also uses FORBIDDEN for policy decisions. Only its specific reuse
// response means that the whole refresh-token family has been revoked.
const REUSE: &str = "Refresh token reuse detected. All tokens in this family have been revoked.";

fn session_ended(status: u16, detail: &ErrorDetail) -> bool {
    match (status, detail.code.as_str()) {
        (401, "UNAUTHORIZED") => true,
        (404, "NOT_FOUND") => detail.message == "Session not found",
        (
            400 | 401 | 403 | 404,
            "REFRESH_TOKEN_REUSE"
            | "REFRESH_TOKEN_EXPIRED"
            | "SESSION_REVOKED"
            | "SESSION_EXPIRED"
            | "TOKEN_FAMILY_REVOKED"
            | "MACHINE_REVOKED"
            | "IDENTITY_FROZEN",
        ) => true,
        (403, "FORBIDDEN") => detail.message == REUSE,
        _ => false,
    }
}

/// Which call failed, which decides what its refusal means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Call {
    Login,
    Refresh,
    Revoke,
}

/// A failed answer from zauth, as read off the response.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Refusal<'a> {
    pub(crate) status: u16,
    /// `Retry-After`, in seconds
    pub(crate) retry_after: Option<u64>,
    /// zauth's `x-request-id`, which finds the request in zauth's logs
    pub(crate) request_id: Option<&'a str>,
}

/// What zauth's failed answer `refusal` with `body` means for `call`.
pub(crate) fn failure(call: Call, refusal: Refusal<'_>, body: &[u8]) -> AuthError {
    let Refusal {
        status,
        retry_after,
        request_id,
    } = refusal;
    let detail = serde_json::from_slice::<ErrorBody>(body)
        .ok()
        .map(|b| b.error);
    let code = detail.as_ref().map(|d| d.code.clone()).unwrap_or_default();
    if call == Call::Login && status == 429 {
        return AuthError::Rejected {
            status,
            code,
            message: traced(
                &format!(
                    "Too many sign-in attempts for this email or from this network; \
                     zauth refuses them for now, try again {}",
                    retry_in(retry_after)
                ),
                request_id,
            ),
        };
    }
    if status == 429 || status >= 500 {
        return AuthError::Unavailable(traced(
            &format!("The ZID sign-in service is unavailable (status {status}); retry later"),
            request_id,
        ));
    }
    match (call, status) {
        (Call::Login, 401) => crate::opaque::refused(request_id),
        (Call::Refresh, _) if detail.as_ref().is_some_and(|d| session_ended(status, d)) => {
            AuthError::ReauthRequired(traced(
                "Your ZID sign-in ended; sign in again with `aura login` or /login",
                request_id,
            ))
        }
        (Call::Refresh, _) => AuthError::Unavailable(traced(
            &format!("Could not renew ZID (status {status}); your saved sign-in was kept"),
            request_id,
        )),
        _ => AuthError::Rejected {
            status,
            code,
            message: traced(
                &detail.map(|d| shown(&d.message)).unwrap_or_default(),
                request_id,
            ),
        },
    }
}

/// `message`, naming zauth's request when there is one.
pub(crate) fn traced(message: &str, request_id: Option<&str>) -> String {
    match request_id {
        Some(id) if message.is_empty() => format!("zauth request {id}"),
        Some(id) => format!("{message} (zauth request {id})"),
        None => message.to_string(),
    }
}

/// When a refusal with `Retry-After` of `secs` ends, as the user reads it.
fn retry_in(secs: Option<u64>) -> String {
    match secs {
        None => "later".to_string(),
        Some(secs) if secs < 90 => format!("in {secs} seconds"),
        Some(secs) => format!("in about {} minutes", secs.div_ceil(60)),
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

    fn status(status: u16) -> Refusal<'static> {
        Refusal {
            status,
            ..Refusal::default()
        }
    }

    #[test]
    fn refusals_read_by_call_and_status() {
        let login = failure(Call::Login, status(401), &body("UNAUTHORIZED", "x"));
        assert!(matches!(login, AuthError::Rejected { status: 401, .. }));
        assert!(login.to_string().contains("not accepted"), "{login}");
        for (http, code, message) in [
            (401, "UNAUTHORIZED", ""),
            (403, "FORBIDDEN", REUSE),
            (403, "MACHINE_REVOKED", ""),
            (400, "REFRESH_TOKEN_EXPIRED", ""),
            (404, "NOT_FOUND", "Session not found"),
        ] {
            assert!(matches!(
                failure(Call::Refresh, status(http), &body(code, message)),
                AuthError::ReauthRequired(_)
            ));
        }
        for call in [Call::Login, Call::Refresh, Call::Revoke] {
            for code in [500, 503] {
                assert!(matches!(
                    failure(call, status(code), b""),
                    AuthError::Unavailable(_)
                ));
            }
        }
        for call in [Call::Refresh, Call::Revoke] {
            assert!(matches!(
                failure(call, status(429), b""),
                AuthError::Unavailable(_)
            ));
        }
    }

    #[test]
    fn an_ambiguous_refresh_refusal_does_not_end_the_session() {
        assert!(matches!(
            failure(
                Call::Refresh,
                status(404),
                &body("NOT_FOUND", "Route not found")
            ),
            AuthError::Unavailable(_)
        ));
        for http in [400, 401, 403, 404, 502] {
            for answer in [vec![], b"<html>".to_vec(), body("FORBIDDEN", "PRIVATE")] {
                let error = failure(Call::Refresh, status(http), &answer);
                assert!(matches!(error, AuthError::Unavailable(_)));
                assert!(!error.to_string().contains("PRIVATE"));
            }
        }
    }

    #[test]
    fn a_locked_sign_in_says_so_and_when_it_ends() {
        let refusal = Refusal {
            status: 429,
            retry_after: Some(840),
            request_id: None,
        };
        let error = failure(Call::Login, refusal, &body("RATE_LIMITED", "x"));
        assert!(
            matches!(error, AuthError::Rejected { status: 429, .. }),
            "{error}"
        );
        let text = error.to_string();
        assert!(text.contains("Too many sign-in attempts"), "{text}");
        assert!(text.contains("in about 14 minutes"), "{text}");
        let soon = Refusal {
            retry_after: Some(30),
            ..refusal
        };
        let text = failure(Call::Login, soon, b"").to_string();
        assert!(text.contains("in 30 seconds"), "{text}");
    }

    #[test]
    fn refusals_name_zauths_request() {
        let refusal = |code| Refusal {
            status: code,
            retry_after: None,
            request_id: Some("4dcd372f"),
        };
        for (call, code) in [
            (Call::Login, 401),
            (Call::Login, 403),
            (Call::Login, 429),
            (Call::Login, 500),
            (Call::Refresh, 401),
            (Call::Revoke, 400),
        ] {
            let text = failure(call, refusal(code), b"").to_string();
            assert!(
                text.contains("zauth request 4dcd372f"),
                "{call:?} {code}: {text}"
            );
        }
    }

    #[test]
    fn other_refusals_carry_zauths_code_and_a_short_message() {
        let long = "m".repeat(500);
        let AuthError::Rejected {
            status,
            code,
            message,
        } = failure(
            Call::Login,
            self::status(400),
            &body("INVALID_REQUEST", &long),
        )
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
        let error = failure(Call::Revoke, status(400), b"<html>");
        assert!(matches!(
            error,
            AuthError::Rejected { status: 400, ref code, ref message } if code.is_empty() && message.is_empty()
        ));
    }
}
