//! Names of managed account VMs, one rule for the hub and the node.
//!
//! Slot 0 of an account is `aura-vm-` and 32 lowercase hex digits of the
//! owner hash; every further slot appends a canonical decimal ordinal,
//! `-1` to `-32767` (the API's `smallint` column,
//! `docs/managed-member-slots.md`). The hub checks a selected name with
//! [`account_slot`]; a node checks its own claimed name with
//! [`owner_hash`] before it opens workspace seed and recovery routes.

/// Every managed account VM's name starts with this.
const PREFIX: &str = "aura-vm-";

/// Whether `selected` is one of the slots of the account whose slot 0 is
/// `base`: `base` itself or `base-<n>`, n a canonical ordinal from 1 to
/// 32767 (no sign, no leading zero).
#[must_use]
pub fn account_slot(base: &str, selected: &str) -> bool {
    selected == base
        || selected
            .strip_prefix(base)
            .and_then(|suffix| suffix.strip_prefix('-'))
            .is_some_and(|n| {
                n.parse::<i16>()
                    .is_ok_and(|ordinal| ordinal >= 1 && ordinal.to_string() == n)
            })
}

/// The 32 lowercase hex digits of owner hash a managed VM name `name`
/// carries, for slot 0 and every canonical slot ordinal; `None` for any
/// other name.
#[must_use]
pub fn owner_hash(name: &str) -> Option<&str> {
    let rest = name.strip_prefix(PREFIX)?;
    let hash = rest.get(..32)?;
    if !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    account_slot(&name[..PREFIX.len() + 32], name).then_some(hash)
}

#[cfg(test)]
mod tests {
    use super::{account_slot, owner_hash};

    const HASH: &str = "0123abcd4567ef890123456789abcdef";

    #[test]
    fn owner_hash_reads_every_canonical_slot() {
        for suffix in ["", "-1", "-3", "-63", "-64", "-32767"] {
            let name = format!("aura-vm-{HASH}{suffix}");
            assert_eq!(owner_hash(&name), Some(HASH), "{name}");
        }
    }

    #[test]
    fn owner_hash_refuses_other_names() {
        for suffix in [
            "-0", "-01", "-32768", "-", "--1", "-+1", "-1-2", "-1a", "1", "a",
        ] {
            let name = format!("aura-vm-{HASH}{suffix}");
            assert_eq!(owner_hash(&name), None, "{name}");
        }
        for name in [
            "aura-vm-0123abcd4567ef890123456789abcde",
            "aura-vm-0123abcd4567ef890123456789abcdeF",
            "aura-vm-0123abcd4567ef890123456789abcdeg",
            "aura-vm-0123abcd4567ef890123456789abcde-1",
            "aura-agent-0123abcd4567ef890123456789abcdef",
            "aura-re36-3f9c",
            "aura-vm-",
            "",
        ] {
            assert_eq!(owner_hash(name), None, "{name}");
        }
    }

    #[test]
    fn owner_hash_handles_multibyte_names_without_panicking() {
        assert_eq!(owner_hash("aura-vm-ééééééééééééééééé"), None);
        assert_eq!(owner_hash(&format!("aura-vm-{HASH}-é")), None);
    }

    #[test]
    fn account_slot_matches_base_and_ordinals_only() {
        assert!(account_slot("one", "one"));
        assert!(account_slot("one", "one-32767"));
        assert!(!account_slot("one", "one-0"));
        assert!(!account_slot("one", "two-1"));
    }
}
