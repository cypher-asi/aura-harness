//! zauth's login challenge and the machine key that signs it.
//!
//! The canonical form is byte for byte zauth's
//! `zid_crypto::canonicalize_challenge`; a test pins it against bytes
//! zauth produced, so a drift on either side fails here first.

use base64::Engine;
use serde::Deserialize;
use uuid::Uuid;

use super::{err, ZauthError};

/// Purpose string of the signing context zauth verifies login challenges
/// under (zauth `zid-crypto` `SignaturePurpose::MachineChallenge`).
const MACHINE_CHALLENGE_PURPOSE: &str = "zauth-machine-challenge";

/// Signs zauth login challenges with the machine key.
pub trait ChallengeSigner: Send + Sync {
    /// Sign the base64 `challenge` of the challenge endpoint; returns the
    /// hex signature `POST /v1/auth/login/machine` expects.
    fn sign_challenge(&self, challenge_b64: &str) -> Result<String, ZauthError>;
}

/// Entity type of a zid challenge (zauth `zid-crypto` `EntityType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[repr(u8)]
pub enum EntityType {
    Machine = 0x01,
    Wallet = 0x02,
    Email = 0x03,
}

/// The zid `Challenge` zauth sends, base64 of its JSON.
#[derive(Debug, Clone, Deserialize)]
pub struct Challenge {
    pub challenge_id: Uuid,
    pub entity_id: Uuid,
    pub entity_type: EntityType,
    pub purpose: String,
    pub aud: String,
    pub iat: u64,
    pub exp: u64,
    pub nonce: [u8; 32],
}

impl Challenge {
    /// Decode the base64 challenge of `GET /v1/auth/challenge`.
    pub fn from_base64(challenge_b64: &str) -> Result<Self, ZauthError> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(challenge_b64.trim())
            .map_err(|_| err("zauth challenge is not base64"))?;
        serde_json::from_slice(&bytes)
            .map_err(|e| err(format!("zauth challenge is not a zid challenge: {e}")))
    }
}

/// The 130-byte message a machine key signs for a challenge:
/// version (1) = 0x01, challenge_id (16), entity_id (16), entity_type (1),
/// purpose (16, zero padded), aud (32, zero padded), iat (8, big-endian),
/// exp (8, big-endian), nonce (32). A longer purpose or aud is cut, as
/// zauth cuts it.
pub fn canonicalize_challenge(challenge: &Challenge) -> Vec<u8> {
    let mut message = Vec::with_capacity(130);
    message.push(0x01);
    message.extend_from_slice(challenge.challenge_id.as_bytes());
    message.extend_from_slice(challenge.entity_id.as_bytes());
    message.push(challenge.entity_type as u8);
    message.extend_from_slice(&padded::<16>(&challenge.purpose));
    message.extend_from_slice(&padded::<32>(&challenge.aud));
    message.extend_from_slice(&challenge.iat.to_be_bytes());
    message.extend_from_slice(&challenge.exp.to_be_bytes());
    message.extend_from_slice(&challenge.nonce);
    message
}

/// `text`'s bytes in `N` bytes: cut when longer, zero padded when shorter.
fn padded<const N: usize>(text: &str) -> [u8; N] {
    let mut field = [0u8; N];
    for (slot, byte) in field.iter_mut().zip(text.bytes()) {
        *slot = byte;
    }
    field
}

/// The signing context zauth verifies login challenges under.
pub fn machine_challenge_context() -> Result<zid::SigningContext, ZauthError> {
    zid::SigningContext::new(zid::SigningRole::Machine, MACHINE_CHALLENGE_PURPOSE)
        .map_err(|e| err(format!("zid signing context: {e}")))
}

/// Signs challenges with a zid machine key pair.
///
/// zid derives the machine key from the 32-byte seed in the service's
/// credential (`ZAUTH_MACHINE_KEY`), the identity and machine ids and the
/// key epoch. The derived key pair is zeroized on drop; `Debug` shows only
/// the machine id.
pub struct ZidMachineSigner {
    machine_id: Uuid,
    keypair: zid::MachineKeyPair,
}

impl ZidMachineSigner {
    /// Derive the machine key from the hex seed (64 hex digits). The error
    /// never repeats the seed.
    pub fn from_hex_seed(
        seed_hex: &str,
        identity_id: Uuid,
        machine_id: Uuid,
        epoch: u64,
    ) -> Result<Self, ZauthError> {
        let mut seed = [0u8; 32];
        hex::decode_to_slice(seed_hex.trim(), &mut seed).map_err(|_| {
            err("ZAUTH_MACHINE_KEY must be the 32-byte machine key seed as 64 hex digits")
        })?;
        let neural_key = zid::NeuralKey::from_bytes(&seed);
        seed.fill(0);
        // The capabilities zauth's `zid-client` enrolls a service machine
        // with; they don't change the key bytes.
        let capabilities =
            zid::MachineKeyCapabilities::AUTHENTICATE.union(zid::MachineKeyCapabilities::SIGN);
        let keypair = zid::derive_machine_keypair(
            &neural_key,
            zid::IdentityId::new(*identity_id.as_bytes()),
            zid::MachineId::new(*machine_id.as_bytes()),
            epoch,
            capabilities,
        )
        .map_err(|e| err(format!("deriving the zauth machine key failed: {e}")))?;
        Ok(Self {
            machine_id,
            keypair,
        })
    }

    /// The public key zauth must have enrolled for this machine.
    pub fn public_key(&self) -> zid::MachinePublicKey {
        self.keypair.public_key()
    }
}

impl std::fmt::Debug for ZidMachineSigner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZidMachineSigner")
            .field("machine_id", &self.machine_id)
            .finish_non_exhaustive()
    }
}

impl ChallengeSigner for ZidMachineSigner {
    fn sign_challenge(&self, challenge_b64: &str) -> Result<String, ZauthError> {
        let challenge = Challenge::from_base64(challenge_b64)?;
        if challenge.entity_type != EntityType::Machine || challenge.entity_id != self.machine_id {
            return Err(err(format!(
                "zauth sent a challenge for {:?} {}, not for machine {}; not signing it",
                challenge.entity_type, challenge.entity_id, self.machine_id
            )));
        }
        let message = canonicalize_challenge(&challenge);
        let signature = self
            .keypair
            .sign(&machine_challenge_context()?, &message)
            .map_err(|e| err(format!("signing the zauth challenge failed: {e}")))?;
        Ok(hex::encode(signature.to_bytes()))
    }
}
