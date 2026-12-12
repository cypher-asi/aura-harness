//! Reading a placement's owner from `placements.json` files written
//! before zID.
//!
//! Machines placed under a zOS user id are not migrated (zID is the only
//! sign-in). Such an owner, or any other this build can't read, reads as
//! the one zID owner no identity has ([`retired`]), so the placement
//! still loads with the rest of the file and its machine stays listed,
//! but nobody signed in now manages it. The old user id isn't kept: the
//! cloud engine reads no raw user identity. Failing the whole file
//! instead would drop every other placement with it.

use aura_core_auth::Owner;
use serde::{Deserialize, Deserializer};

/// `deserialize_with` for [`super::PlacedAgent::owner`].
pub(super) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Owner>, D::Error> {
    let Some(raw) = Option::<serde_json::Value>::deserialize(deserializer)? else {
        return Ok(None);
    };
    Ok(Some(owner_of(&raw)))
}

/// The owner of every placement from before zID: no zID identity id
/// looks like it (they are UUIDs).
fn retired() -> Owner {
    Owner::Zid {
        user_id: "retired-zos-owner".to_string(),
    }
}

fn owner_of(raw: &serde_json::Value) -> Owner {
    Owner::deserialize(raw).unwrap_or_else(|_| retired())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn current_owners_read_as_they_are() {
        let zid = Owner::Zid {
            user_id: "4f1c".into(),
        };
        assert_eq!(owner_of(&serde_json::to_value(&zid).unwrap()), zid);
        assert_eq!(owner_of(&json!({ "kind": "local" })), Owner::Local);
    }

    #[test]
    fn a_zos_owner_reads_as_a_zid_owner_nobody_has() {
        let owner = owner_of(&json!({ "kind": "zos", "user_id": "alice" }));
        assert_eq!(owner, retired());
        let someone = Owner::Zid {
            user_id: "alice".into(),
        };
        assert!(!someone.manages(&owner));
    }
}
