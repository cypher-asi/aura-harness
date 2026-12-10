//! What Aura reads of a zauth access token: who it is for and when it
//! expires. The token is not verified here; the services it is sent to
//! verify it against zauth's keys, and they read the same `sub`.

use aura_core_auth::AuthError;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Utc};
use serde::Deserialize;

/// The claims read from an access token.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Claims {
    /// The zID identity id
    pub(crate) subject: String,
    /// When the token expires, when it says
    pub(crate) expires_at: Option<DateTime<Utc>>,
}

#[derive(Deserialize)]
struct Payload {
    sub: Option<String>,
    exp: Option<i64>,
}

/// The claims of JWT `token`.
///
/// # Errors
///
/// [`AuthError::Malformed`] when `token` isn't a JWT naming its subject.
pub(crate) fn claims(token: &str) -> Result<Claims, AuthError> {
    let malformed = || AuthError::Malformed("zID returned an unreadable access token".into());
    let mut parts = token.split('.');
    let (Some(_), Some(payload), Some(_), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(malformed());
    };
    let bytes = URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .map_err(|_| malformed())?;
    let payload: Payload = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
    let subject = payload
        .sub
        .filter(|sub| !sub.trim().is_empty())
        .ok_or_else(malformed)?;
    Ok(Claims {
        subject,
        expires_at: payload.exp.and_then(|exp| DateTime::from_timestamp(exp, 0)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jwt(payload: &str) -> String {
        format!(
            "{}.{}.sig",
            URL_SAFE_NO_PAD.encode(br#"{"alg":"EdDSA"}"#),
            URL_SAFE_NO_PAD.encode(payload)
        )
    }

    #[test]
    fn the_subject_and_expiry_are_read() {
        let claims = claims(&jwt(r#"{"sub":"id-1","exp":1700000000}"#)).unwrap();
        assert_eq!(claims.subject, "id-1");
        assert_eq!(claims.expires_at.unwrap().timestamp(), 1_700_000_000);
    }

    #[test]
    fn tokens_without_a_subject_or_shape_are_malformed() {
        for token in [
            jwt(r#"{"exp":1}"#),
            jwt(r#"{"sub":" "}"#),
            "not-a-jwt".to_string(),
            "a.b.c.d".to_string(),
            "a.%%%.c".to_string(),
        ] {
            assert!(
                matches!(claims(&token), Err(AuthError::Malformed(_))),
                "{token}"
            );
        }
    }
}
