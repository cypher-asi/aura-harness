//! zauth's OPAQUE cipher suite and the client's two login steps.
//!
//! zauth (`zid-crypto::ZeroAuthOpaque`) runs OPAQUE over Ristretto255 for
//! the OPRF and key exchange, TripleDH with SHA-512, and Argon2id at its
//! default parameters as the key stretching function. Requests carry
//! opaque-ke's binary encoding; zauth answers with the `serde_json`
//! encoding of its message.

use aura_core_auth::AuthError;
use opaque_ke::{
    CipherSuite, ClientLogin, ClientLoginFinishParameters, CredentialResponse, Ristretto255,
    TripleDh,
};
use rand_core::OsRng;

/// zauth's OPAQUE suite.
pub struct ZauthOpaque;

impl CipherSuite for ZauthOpaque {
    type OprfCs = Ristretto255;
    type KeyExchange = TripleDh<Ristretto255, sha2::Sha512>;
    type Ksf = opaque_ke::argon2::Argon2<'static>;
}

/// A login begun: the request zauth is sent and the state that finishes it.
pub(crate) struct Started {
    pub(crate) request: Vec<u8>,
    pub(crate) state: ClientLogin<ZauthOpaque>,
}

/// Begin a login with `password`.
///
/// # Errors
///
/// [`AuthError::Invalid`] when the password can't be used.
pub(crate) fn start(password: &[u8]) -> Result<Started, AuthError> {
    let started = ClientLogin::<ZauthOpaque>::start(&mut OsRng, password)
        .map_err(|_| AuthError::Invalid("That password can't be used".into()))?;
    Ok(Started {
        request: started.message.serialize().to_vec(),
        state: started.state,
    })
}

/// Finish `state` with zauth's `response` (its `serde_json` bytes):
/// the finalization zauth is sent. `request_id` is zauth's id of the
/// request that answered `response`.
///
/// # Errors
///
/// [`AuthError::Malformed`] for a response that isn't one, and
/// [`AuthError::Rejected`] (401, [`NOT_VERIFIED`]) when the password
/// doesn't match: OPAQUE tells that here, before zauth is asked again.
pub(crate) fn finish(
    state: ClientLogin<ZauthOpaque>,
    password: &[u8],
    response: &[u8],
    request_id: Option<&str>,
) -> Result<Vec<u8>, AuthError> {
    let response: CredentialResponse<ZauthOpaque> = serde_json::from_slice(response)
        .map_err(|_| AuthError::Malformed("zID returned an unexpected sign-in answer".into()))?;
    let finished = state
        .finish(
            &mut OsRng,
            password,
            response,
            ClientLoginFinishParameters::default(),
        )
        .map_err(|_| not_verified(request_id))?;
    Ok(finished.message.serialize().to_vec())
}

/// The code of a password that did not verify on this device.
pub(crate) const NOT_VERIFIED: &str = "PASSWORD_NOT_VERIFIED";

/// zauth refused the password itself (its 401 at the second step).
pub(crate) fn refused(request_id: Option<&str>) -> AuthError {
    AuthError::Rejected {
        status: 401,
        code: "INVALID_CREDENTIALS".into(),
        message: crate::wire::traced("That email and password were not accepted", request_id),
    }
}

/// The password did not verify against zauth's answer to the first step.
/// zauth answers an unknown email and a locked account with a stand-in
/// for the password file, so this is all a client can know.
fn not_verified(request_id: Option<&str>) -> AuthError {
    AuthError::Rejected {
        status: 401,
        code: NOT_VERIFIED.into(),
        message: crate::wire::traced(
            "That email and password were not accepted. zauth answers a wrong password, \
             an email with no zID account and an account locked after repeated attempts \
             (for up to 15 minutes) the same way, so this device can't tell which",
            request_id,
        ),
    }
}
