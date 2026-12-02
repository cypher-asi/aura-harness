//! Sealing a value under the vault key. The sealed plaintext holds the
//! entry's name, version and kind beside the value; `SealCipher` takes
//! no associated data, so opening checks those three against the meta
//! row. A row copied over another entry's, or an older version put
//! back, fails to open and is never used.

use crate::entry::EntryMeta;
use crate::error::VaultError;
use crate::keyring::VaultKey;
use crate::name::EntryName;
use crate::value::{SecretKind, SecretValue};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// The value row's key.
pub(crate) fn row_key(name: &EntryName) -> Vec<u8> {
    format!("val/{name}").into_bytes()
}

#[derive(Serialize)]
struct BodyRef<'a> {
    name: &'a str,
    version: u64,
    kind: SecretKind,
    username: Option<&'a str>,
    secret: &'a str,
    expires_at_ms: Option<u64>,
}

#[derive(Deserialize)]
struct Body {
    name: String,
    version: u64,
    kind: SecretKind,
    #[serde(default)]
    username: Option<String>,
    secret: String,
    #[serde(default)]
    expires_at_ms: Option<u64>,
}

impl Body {
    /// The value it holds; its strings move into `Zeroizing` unread.
    fn into_value(self) -> SecretValue {
        match self.kind {
            SecretKind::ApiKey => SecretValue::ApiKey(Zeroizing::new(self.secret)),
            SecretKind::Generic => SecretValue::Generic(Zeroizing::new(self.secret)),
            SecretKind::Token => SecretValue::Token {
                value: Zeroizing::new(self.secret),
                expires_at_ms: self.expires_at_ms,
            },
            SecretKind::UsernamePassword => SecretValue::UsernamePassword {
                username: Zeroizing::new(self.username.unwrap_or_default()),
                password: Zeroizing::new(self.secret),
            },
        }
    }
}

/// `value` as version `version` of `name`, sealed under `key`.
pub(crate) fn seal(
    key: &VaultKey,
    name: &EntryName,
    version: u64,
    value: &SecretValue,
) -> Result<Zeroizing<Vec<u8>>, VaultError> {
    let body = BodyRef {
        name: name.as_str(),
        version,
        kind: value.kind(),
        username: value.username(),
        secret: value.expose(),
        expires_at_ms: value.expires_at_ms(),
    };
    let plain = Zeroizing::new(
        serde_json::to_vec(&body).map_err(|e| VaultError::corrupt(format!("val/{name}"), &e))?,
    );
    key.cipher
        .seal(&plain)
        .map(Zeroizing::new)
        .map_err(|e| VaultError::store(format!("sealing `{name}`"), e))
}

/// The value sealed in `sealed`, checked against `meta`.
pub(crate) fn open(
    key: &VaultKey,
    meta: &EntryMeta,
    sealed: &[u8],
) -> Result<SecretValue, VaultError> {
    let name = &meta.name;
    let plain = Zeroizing::new(
        key.cipher
            .open(sealed)
            .map_err(|_| VaultError::Unreadable { name: name.clone() })?,
    );
    let body: Body = serde_json::from_slice(&plain).map_err(|_| VaultError::Tampered {
        name: name.clone(),
        what: "it doesn't decode",
    })?;
    let mismatch = if body.name != name.as_str() {
        Some("name")
    } else if body.version != meta.version {
        Some("version")
    } else if body.kind != meta.kind {
        Some("kind")
    } else {
        None
    };
    // Built before checking so a refused body's strings drop zeroized.
    let value = body.into_value();
    match mismatch {
        Some(what) => Err(VaultError::Tampered {
            name: name.clone(),
            what,
        }),
        None => Ok(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::NewMeta;
    use crate::keyring::stage_new;
    use crate::rows::Batch;

    fn key() -> VaultKey {
        stage_new(&mut Batch::default(), 1)
    }

    fn meta(name: &str, value: &SecretValue) -> EntryMeta {
        let name = EntryName::new(name).unwrap();
        EntryMeta::create(&name, value, NewMeta::default(), String::new(), 0)
    }

    #[test]
    fn every_kind_round_trips() {
        let key = key();
        for value in [
            SecretValue::api_key("k1"),
            SecretValue::login("alice", "pw"),
            SecretValue::token("t1", Some(42)),
            SecretValue::generic("g1"),
        ] {
            let meta = meta("a", &value);
            let sealed = seal(&key, &meta.name, 1, &value).unwrap();
            let back = open(&key, &meta, &sealed).unwrap();
            assert_eq!(back.kind(), value.kind());
            assert_eq!(back.expose(), value.expose());
            assert_eq!(back.username(), value.username());
            assert_eq!(back.expires_at_ms(), value.expires_at_ms());
        }
    }

    #[test]
    fn a_body_for_another_entry_version_or_kind_is_tampered() {
        let key = key();
        let value = SecretValue::api_key("k");
        let a = meta("a", &value);
        let sealed = seal(&key, &a.name, 1, &value).unwrap();
        let b = meta("b", &value);
        let what = |meta: &EntryMeta| match open(&key, meta, &sealed) {
            Err(VaultError::Tampered { what, .. }) => what,
            other => panic!("{other:?}"),
        };
        assert_eq!(what(&b), "name");
        let mut newer = a.clone();
        newer.version = 2;
        assert_eq!(what(&newer), "version");
        let mut generic = a;
        generic.kind = SecretKind::Generic;
        assert_eq!(what(&generic), "kind");
    }

    #[test]
    fn another_key_cant_open_it() {
        let value = SecretValue::api_key("k");
        let meta = meta("a", &value);
        let sealed = seal(&key(), &meta.name, 1, &value).unwrap();
        assert!(matches!(
            open(&key(), &meta, &sealed),
            Err(VaultError::Unreadable { .. })
        ));
    }
}
