//! The clock and the randomness launch reads, injected so tests decide
//! both: leases, the boot deadline and `retry_after` never wait in a test.

/// Milliseconds since an epoch the caller chooses.
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> i64;
}

/// Secure random bytes: generations, launch ids and mesh tokens.
pub trait Entropy: Send + Sync {
    fn bytes32(&self) -> [u8; 32];
}
