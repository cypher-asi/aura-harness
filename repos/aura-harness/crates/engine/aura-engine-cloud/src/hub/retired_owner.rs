//! Reading a placement's owner from `placements.json` files written
//! before zID.
//!
//! Machines placed under a zOS user id belong to this computer's local
//! profile, as a machine placed while signed out does: the person signed
//! in here manages them, and they spend that profile's plans. The old
//! user id isn't kept. An earlier build rewrote those owners to the zID
//! sentinel [`RETIRED_ZOS`], which no identity has, and a claim then
//! named that sentinel's plan secrets on a machine still labelled for
//! the old identity; the node refused it and every such agent stalled.
//! That sentinel reads as the local profile too, so a file already
//! rewritten comes back. Any other owner this build can't read does the
//! same. Failing the whole file instead would drop every other placement
//! with it.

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

/// What an earlier build wrote in place of a zOS owner. No zID identity
/// id looks like it (they are UUIDs), and it is not an owner anyone can
/// sign in as.
const RETIRED_ZOS: &str = "retired-zos-owner";

fn owner_of(raw: &serde_json::Value) -> Owner {
    match Owner::deserialize(raw) {
        Ok(Owner::Zid { user_id }) if user_id == RETIRED_ZOS => Owner::Local,
        Ok(owner) => owner,
        Err(_) => Owner::Local,
    }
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
    fn a_zos_owner_reads_as_this_computers_local_profile() {
        let owner = owner_of(&json!({ "kind": "zos", "user_id": "alice" }));
        assert_eq!(owner, Owner::Local);
        let someone = Owner::Zid {
            user_id: "4f1c".into(),
        };
        assert!(someone.manages(&owner), "a zID sign-in manages this computer");
        assert!(Owner::Local.manages(&owner));
        assert_eq!(
            owner_of(&json!({ "kind": "zid", "user_id": RETIRED_ZOS })),
            Owner::Local,
            "a file an earlier build already rewrote"
        );
    }
}
