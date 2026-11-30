//! Stamps: a cheap version of each row (a file's size, time and name),
//! so a pass of a large store reads again only the rows that changed
//! since the last ([`Domain::stamps`]).

use super::sync::Digested;
use super::Domain;
use aura_db::Table;
use aura_store_db::SealCipher;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

/// One row as [`Domain::stamps`] lists it: no body, a stamp that changes
/// whenever the body does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamped {
    pub table: Table,
    pub key: Vec<u8>,
    pub stamp: Vec<u8>,
}

type Entry = (&'static str, Table, Vec<u8>);

/// A row's last stamp, and the digest of its body then.
type Known = (Vec<u8>, Vec<u8>);

/// Each stamped row's last stamp and the digest of its body then, by
/// domain, table and key. Shared by the passes of one sync.
#[derive(Debug, Clone, Default)]
pub(crate) struct StampCache(Arc<Mutex<HashMap<Entry, Known>>>);

impl StampCache {
    fn get(&self, entry: &Entry, stamp: &[u8]) -> Option<Vec<u8>> {
        let map = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        map.get(entry)
            .filter(|(known, _)| known.as_slice() == stamp)
            .map(|(_, digest)| digest.clone())
    }

    fn put(&self, entry: Entry, stamp: Vec<u8>, digest: Vec<u8>) {
        let mut map = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        map.insert(entry, (stamp, digest));
    }
}

/// `domain`'s rows by stamps: the bodies of rows whose stamp is new are
/// read and digested, the others keep their digest and no body. `None`
/// when the domain has no stamps.
///
/// # Errors
/// Why the listing or a body couldn't be read.
pub(crate) fn stamped_rows(
    domain: &dyn Domain,
    cache: &StampCache,
    cipher: &SealCipher,
) -> Option<Result<BTreeMap<Table, Vec<Digested>>, String>> {
    let listed = match domain.stamps()? {
        Ok(listed) => listed,
        Err(why) => return Some(Err(why)),
    };
    let mut rows: BTreeMap<Table, Vec<Digested>> = BTreeMap::new();
    for Stamped { table, key, stamp } in listed {
        let entry = (domain.name(), table, key.clone());
        let row = match cache.get(&entry, &stamp) {
            Some(digest) => Digested {
                key,
                plain: None,
                digest,
            },
            None => match domain.read(table, &key) {
                Ok(Some(plain)) => {
                    let digest = cipher.digest(&plain).to_vec();
                    cache.put(entry, stamp, digest.clone());
                    Digested {
                        key,
                        plain: Some(plain),
                        digest,
                    }
                }
                // Gone since it was listed.
                Ok(None) => continue,
                Err(why) => return Some(Err(why)),
            },
        };
        rows.entry(table).or_default().push(row);
    }
    for list in rows.values_mut() {
        list.sort_by(|a, b| a.key.cmp(&b.key));
        list.dedup_by(|a, b| a.key == b.key);
    }
    Some(Ok(rows))
}
