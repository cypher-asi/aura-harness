//! The node token and its hash (`docs/cloud-boot/README.md`, "Decisions").
//!
//! The client generates 32 random bytes, sends their BLAKE3 hash at start
//! and the token with each advance. The server keeps only the hash and
//! hands the token to the node at `claim`, so a lost reply loses nothing.

use crate::wire::WireError;
use serde::{Deserialize, Serialize};
use std::fmt;

/// The node's bearer token: 32 bytes, 64 lowercase hex on the wire. Its
/// `Debug` never shows it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct NodeToken([u8; 32]);

impl NodeToken {
    /// A token from bytes the caller drew from a secure random source.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The token as 64 lowercase hex, to hand to the node.
    #[must_use]
    pub fn reveal(&self) -> String {
        hex::encode(self.0)
    }

    /// The hash the launch record keeps.
    #[must_use]
    pub fn hash(&self) -> NodeTokenHash {
        NodeTokenHash(*blake3::hash(&self.0).as_bytes())
    }
}

impl fmt::Debug for NodeToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NodeToken(..)")
    }
}

impl TryFrom<String> for NodeToken {
    type Error = WireError;

    fn try_from(text: String) -> Result<Self, WireError> {
        decode(&text).map(Self).ok_or(WireError::InvalidNodeToken)
    }
}

impl From<NodeToken> for String {
    fn from(token: NodeToken) -> Self {
        token.reveal()
    }
}

/// BLAKE3 of a [`NodeToken`]: 64 lowercase hex on the wire.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct NodeTokenHash([u8; 32]);

impl NodeTokenHash {
    /// Whether `token` hashes to this, compared in constant time.
    #[must_use]
    pub fn matches(&self, token: &NodeToken) -> bool {
        blake3::Hash::from_bytes(self.0) == blake3::hash(&token.0)
    }

    #[must_use]
    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }

    /// The hash written as 64 lowercase hex, as the record stores it.
    ///
    /// # Errors
    /// [`WireError::InvalidTokenHash`] for any other text.
    pub fn parse(text: &str) -> Result<Self, WireError> {
        decode(text).map(Self).ok_or(WireError::InvalidTokenHash)
    }
}

impl PartialEq for NodeTokenHash {
    fn eq(&self, other: &Self) -> bool {
        blake3::Hash::from_bytes(self.0) == blake3::Hash::from_bytes(other.0)
    }
}

impl Eq for NodeTokenHash {}

impl fmt::Debug for NodeTokenHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NodeTokenHash({})", self.to_hex())
    }
}

impl TryFrom<String> for NodeTokenHash {
    type Error = WireError;

    fn try_from(text: String) -> Result<Self, WireError> {
        Self::parse(&text)
    }
}

impl From<NodeTokenHash> for String {
    fn from(hash: NodeTokenHash) -> Self {
        hash.to_hex()
    }
}

/// 32 bytes from exactly 64 lowercase hex characters.
fn decode(text: &str) -> Option<[u8; 32]> {
    let lowercase = text
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if text.len() != 64 || !lowercase {
        return None;
    }
    let mut bytes = [0; 32];
    hex::decode_to_slice(text, &mut bytes).ok()?;
    Some(bytes)
}
