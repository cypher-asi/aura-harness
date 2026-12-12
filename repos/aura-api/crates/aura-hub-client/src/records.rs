//! The wire of a cloud hub's record copy through aura-api
//! (`/v1/hub/records/{op}`, `docs/cloud-isolation.md` I4): aura-db's rows
//! as JSON, bytes in base64. aura-api's routes and the hub's client both
//! use these, so the two sides can't drift.
//!
//! Bodies travel sealed with the hub's store key; aura-api keeps them
//! without opening them.

use serde::{Deserialize, Serialize};

/// The record ops, as the last part of the route.
pub mod ops {
    pub const LEASE: &str = "lease";
    pub const HEAD: &str = "head";
    pub const HEADS: &str = "heads";
    pub const SCAN: &str = "scan";
    pub const APPEND: &str = "append";
    pub const KEYED_DIGESTS: &str = "keyed-digests";
    pub const KEYED_ROWS: &str = "keyed-rows";
    pub const KEYED_SYNC: &str = "keyed-sync";
    pub const BLOB_IDS: &str = "blob-ids";
    pub const BLOB_BODY: &str = "blob-body";
    pub const BLOB_PUT: &str = "blob-put";
    pub const BLOB_DELETE: &str = "blob-delete";
}

/// The route of `op`.
#[must_use]
pub fn path(op: &str) -> String {
    format!("/v1/hub/records/{op}")
}

/// `serde(with)` for bytes as standard base64.
pub mod b64 {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    use serde::{Deserialize, Deserializer, Serializer};

    /// # Errors
    /// Never, but serde's signature.
    pub fn serialize<S: Serializer>(bytes: &[u8], out: S) -> Result<S::Ok, S::Error> {
        out.serialize_str(&STANDARD.encode(bytes))
    }

    /// # Errors
    /// When the text isn't base64.
    pub fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(input)?;
        STANDARD.decode(text).map_err(serde::de::Error::custom)
    }

    /// Optional bytes.
    pub mod option {
        use super::STANDARD;
        use base64::Engine;
        use serde::{Deserialize, Deserializer, Serializer};

        /// # Errors
        /// Never, but serde's signature.
        pub fn serialize<S: Serializer>(
            bytes: &Option<Vec<u8>>,
            out: S,
        ) -> Result<S::Ok, S::Error> {
            match bytes {
                Some(bytes) => out.serialize_some(&STANDARD.encode(bytes)),
                None => out.serialize_none(),
            }
        }

        /// # Errors
        /// When the text isn't base64.
        pub fn deserialize<'de, D: Deserializer<'de>>(
            input: D,
        ) -> Result<Option<Vec<u8>>, D::Error> {
            Option::<String>::deserialize(input)?
                .map(|text| STANDARD.decode(text).map_err(serde::de::Error::custom))
                .transpose()
        }
    }

    /// A list of byte strings.
    pub mod list {
        use super::STANDARD;
        use base64::Engine;
        use serde::{Deserialize, Deserializer, Serializer};

        /// # Errors
        /// Never, but serde's signature.
        pub fn serialize<S: Serializer>(list: &[Vec<u8>], out: S) -> Result<S::Ok, S::Error> {
            out.collect_seq(list.iter().map(|bytes| STANDARD.encode(bytes)))
        }

        /// # Errors
        /// When an entry isn't base64.
        pub fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Vec<Vec<u8>>, D::Error> {
            Vec::<String>::deserialize(input)?
                .into_iter()
                .map(|text| STANDARD.decode(text).map_err(serde::de::Error::custom))
                .collect()
        }
    }
}

/// One record entry, sealed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub seq: u64,
    #[serde(with = "b64")]
    pub tx_hash: Vec<u8>,
    #[serde(with = "b64::option", default)]
    pub prev_hash: Option<Vec<u8>>,
    pub kind: i16,
    #[serde(with = "b64")]
    pub body: Vec<u8>,
}

/// An agent's head.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadOf {
    /// The agent, 64 hex.
    pub agent: String,
    pub seq: u64,
    #[serde(with = "b64::option", default)]
    pub hash: Option<Vec<u8>>,
}

/// One keyed row, sealed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keyed {
    #[serde(with = "b64")]
    pub key: Vec<u8>,
    #[serde(with = "b64")]
    pub digest: Vec<u8>,
    #[serde(with = "b64")]
    pub body: Vec<u8>,
}

/// What one table of a `keyed-sync` puts and deletes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableSync {
    /// The table, by its aura-db code.
    pub code: i16,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub put: Vec<Keyed>,
    #[serde(with = "b64::list", default, skip_serializing_if = "Vec::is_empty")]
    pub delete: Vec<Vec<u8>>,
}

/// One keyed row's key and digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Digest {
    #[serde(with = "b64")]
    pub key: Vec<u8>,
    #[serde(with = "b64")]
    pub digest: Vec<u8>,
}

/// One blob chunk, sealed; `body` empty in a listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chunk {
    #[serde(with = "b64")]
    pub hash: Vec<u8>,
    pub chunk: u32,
    #[serde(with = "b64")]
    pub digest: Vec<u8>,
    #[serde(with = "b64", default)]
    pub body: Vec<u8>,
}

/// What an op asks: the fields it needs, the rest left out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    /// The agent, 64 hex (record ops).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// The lease's length (`lease`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl_secs: Option<u64>,
    /// Where a scan starts, and how many it reads (`scan`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// The rows to append (`append`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Row>,
    /// The table, by its aura-db code (keyed and blob ops).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<i16>,
    /// Each table's rows to put and keys to delete, landing together
    /// (`keyed-sync`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sync: Vec<TableSync>,
    /// A chunk to read (`blob-body`: `hash` and `chunk`) or keep
    /// (`blob-put`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<Chunk>,
    /// Blobs to delete (`blob-delete`).
    #[serde(with = "b64::list", default, skip_serializing_if = "Vec::is_empty")]
    pub hashes: Vec<Vec<u8>>,
}

/// What an op answers: the fields it gives.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    /// The head after an append, or the head asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<HeadOf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heads: Vec<HeadOf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Row>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keyed: Vec<Keyed>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub digests: Vec<Digest>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chunks: Vec<Chunk>,
    /// A chunk's body (`blob-body`); `None` when it isn't kept.
    #[serde(with = "b64::option", default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Vec<u8>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_and_answers_round_trip_with_bytes_in_base64() {
        let ask = Ask {
            agent: Some("ab".repeat(32)),
            rows: vec![Row {
                seq: 1,
                tx_hash: vec![1, 2],
                prev_hash: None,
                kind: 3,
                body: vec![0, 255],
            }],
            sync: vec![TableSync {
                code: 1,
                put: Vec::new(),
                delete: vec![vec![9]],
            }],
            ..Ask::default()
        };
        let json = serde_json::to_value(&ask).unwrap();
        assert_eq!(json["rows"][0]["body"], "AP8=");
        assert_eq!(json["sync"][0]["delete"][0], "CQ==");
        assert!(json.get("code").is_none());
        assert_eq!(serde_json::from_value::<Ask>(json).unwrap(), ask);
        let answer = Answer {
            body: Some(vec![7]),
            ..Answer::default()
        };
        let json = serde_json::to_value(&answer).unwrap();
        assert_eq!(serde_json::from_value::<Answer>(json).unwrap(), answer);
    }
}
