//! The challenge's canonical bytes and the zid machine signature.

use super::*;

/// The JSON and canonical bytes zauth's own `zid-crypto` produces for this
/// challenge (printed with `canonicalize_challenge` at zauth `07a7dc6`).
const ZAUTH_CHALLENGE_JSON: &str = r#"{"challenge_id":"11111111-2222-4333-8444-555555555555","entity_id":"66666666-7777-4888-9999-aaaaaaaaaaaa","entity_type":"Machine","purpose":"authentication","aud":"zero-id.cypher.io","iat":1797000000,"exp":1797000060,"nonce":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31],"used":false}"#;
const ZAUTH_CANONICAL_HEX: &str = "011111111122224333844455555555555566666666777748889999aaaaaaaaaaaa0161757468656e7469636174696f6e00007a65726f2d69642e6379706865722e696f000000000000000000000000000000000000006b1c0b40000000006b1c0b7c000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

const SEED: &str = "0707070707070707070707070707070707070707070707070707070707070707";

fn zid_signer() -> ZidMachineSigner {
    ZidMachineSigner::from_hex_seed(SEED, identity_id(), machine_id(), 0).unwrap()
}

#[test]
fn canonical_challenge_matches_zauth_byte_for_byte() {
    let challenge = Challenge::from_base64(&b64(ZAUTH_CHALLENGE_JSON.as_bytes())).unwrap();
    let canonical = canonicalize_challenge(&challenge);
    assert_eq!(canonical.len(), 130);
    assert_eq!(hex::encode(canonical), ZAUTH_CANONICAL_HEX);
}

#[test]
fn a_purpose_or_audience_too_long_is_cut_to_its_field() {
    let mut challenge = Challenge::from_base64(&challenge_for(machine_id())).unwrap();
    challenge.purpose = "p".repeat(40);
    challenge.aud = "a".repeat(40);
    let canonical = canonicalize_challenge(&challenge);
    assert_eq!(canonical.len(), 130);
    assert_eq!(&canonical[34..50], "p".repeat(16).as_bytes());
    assert_eq!(&canonical[50..82], "a".repeat(32).as_bytes());
}

#[test]
fn zid_signature_verifies_under_zauths_machine_challenge_context() {
    let signer = zid_signer();
    let challenge_b64 = challenge_for(machine_id());
    let signature_hex = signer.sign_challenge(&challenge_b64).unwrap();

    let signature = zid::Signature::from_bytes(&hex::decode(signature_hex).unwrap()).unwrap();
    let message = canonicalize_challenge(&Challenge::from_base64(&challenge_b64).unwrap());
    let context = machine_challenge_context().unwrap();
    signer
        .public_key()
        .verify(&context, &message, &signature)
        .expect("zauth verifies this signature");

    // Another purpose does not verify: the context is what zauth checks.
    let other =
        zid::SigningContext::new(zid::SigningRole::Machine, "zauth-freeze-approval").unwrap();
    assert!(signer
        .public_key()
        .verify(&other, &message, &signature)
        .is_err());
}

#[test]
fn the_zid_signer_refuses_a_challenge_for_another_machine() {
    let error = zid_signer()
        .sign_challenge(&challenge_for(Uuid::new_v4()))
        .unwrap_err();
    assert!(error.0.contains("not signing"), "{error}");
}

#[test]
fn a_seed_that_is_not_32_hex_bytes_is_refused_without_echoing_it() {
    for bad in ["", "07", &"zz".repeat(32), &"07".repeat(33)] {
        let error = ZidMachineSigner::from_hex_seed(bad, identity_id(), machine_id(), 0)
            .expect_err("a malformed seed is refused");
        assert!(error.0.contains("ZAUTH_MACHINE_KEY"), "{error}");
        if !bad.is_empty() {
            assert!(!error.0.contains(bad), "{error}");
        }
    }
}

#[test]
fn the_signer_never_shows_its_key() {
    let shown = format!("{:?}", zid_signer());
    assert!(shown.contains(MACHINE_ID), "{shown}");
    assert!(!shown.contains(SEED), "{shown}");
}
