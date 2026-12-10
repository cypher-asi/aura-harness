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
/// the finalization zauth is sent.
///
/// # Errors
///
/// [`AuthError::Malformed`] for a response that isn't one, and
/// [`AuthError::Rejected`] (401) when the password doesn't match: OPAQUE
/// tells that here, before zauth is asked again.
pub(crate) fn finish(
    state: ClientLogin<ZauthOpaque>,
    password: &[u8],
    response: &[u8],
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
        .map_err(|_| refused())?;
    Ok(finished.message.serialize().to_vec())
}

/// Wrong email or password, as the sign-in screen says it.
pub(crate) fn refused() -> AuthError {
    AuthError::Rejected {
        status: 401,
        code: "INVALID_CREDENTIALS".into(),
        message: "That email and password were not accepted".into(),
    }
}
