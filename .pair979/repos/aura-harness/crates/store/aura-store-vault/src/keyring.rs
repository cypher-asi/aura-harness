//! The vault key (VK): 32 random bytes that seal every value, kept as
//! `vk/<version:020>` in the `vault` family (sealed there by the store
//! key) and never copied to Postgres. `rekey` replaces it, which makes
//! every older copy of every value unreadable.

use crate::error::VaultError;
use crate::rows::{Batch, Family, Rows};
use aura_store_db::SealCipher;
use zeroize::Zeroizing;

/// The prefix of the vault key's row.
pub(crate) const VK_PREFIX: &[u8] = b"vk/";

/// The key of version `version`'s row.
pub(crate) fn row_key(version: u64) -> Vec<u8> {
    format!("vk/{version:020}").into_bytes()
}

/// A vault key and its version.
pub(crate) struct VaultKey {
    pub(crate) version: u64,
    pub(crate) cipher: SealCipher,
}

impl VaultKey {
    /// 8 hex characters of a keyed hash of `input`.
    pub(crate) fn fingerprint(&self, input: &[u8]) -> String {
        self.cipher.digest(input)[..4]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

/// The newest vault key, if one was made.
pub(crate) fn current(rows: &dyn Rows) -> Result<Option<VaultKey>, VaultError> {
    let Some((key, bytes)) = rows.scan(Family::Vault, VK_PREFIX)?.pop() else {
        return Ok(None);
    };
    let row = String::from_utf8_lossy(&key).into_owned();
    let version = row
        .strip_prefix("vk/")
        .and_then(|version| version.parse::<u64>().ok())
        .ok_or_else(|| corrupt(&row, "its version isn't a number"))?;
    let raw: &[u8; 32] = bytes
        .as_slice()
        .try_into()
        .map_err(|_| corrupt(&row, "it isn't 32 bytes"))?;
    Ok(Some(VaultKey {
        version,
        cipher: SealCipher::new(raw),
    }))
}

fn corrupt(row: &str, detail: &str) -> VaultError {
    VaultError::Corrupt {
        row: row.to_string(),
        detail: detail.to_string(),
    }
}

/// A fresh key at `version`, staged into `batch`.
pub(crate) fn stage_new(batch: &mut Batch, version: u64) -> VaultKey {
    let raw = SealCipher::generate_key();
    let cipher = SealCipher::new(&raw);
    batch.put(
        Family::Vault,
        row_key(version),
        Zeroizing::new(raw.to_vec()),
    );
    VaultKey { version, cipher }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rows::MemoryRows;

    #[test]
    fn the_newest_key_is_current() {
        let rows = MemoryRows::default();
        assert!(current(&rows).unwrap().is_none());
        let mut batch = Batch::default();
        stage_new(&mut batch, 1);
        let second = stage_new(&mut batch, 2);
        rows.write(batch).unwrap();
        let loaded = current(&rows).unwrap().unwrap();
        assert_eq!(loaded.version, 2);
        assert_eq!(loaded.fingerprint(b"x"), second.fingerprint(b"x"));
        assert_eq!(loaded.fingerprint(b"x").len(), 8);
    }

    #[test]
    fn a_short_key_row_is_corrupt() {
        let rows = MemoryRows::default();
        let mut batch = Batch::default();
        batch.put(Family::Vault, row_key(1), Zeroizing::new(vec![1; 5]));
        rows.write(batch).unwrap();
        assert!(matches!(current(&rows), Err(VaultError::Corrupt { .. })));
    }
}
