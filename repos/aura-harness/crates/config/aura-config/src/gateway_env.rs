//! The environment variables that point the harness at the Aura gateway
//! (formerly aura-router), under their new names with the old ones kept.
//!
//! The gateway moved into this repo as `aura-gateway` (`docs/monorepo.md`,
//! decision D5), so the harness reads `AURA_GATEWAY_URL` and
//! `AURA_GATEWAY_JWT`. The old `AURA_ROUTER_URL` and `AURA_ROUTER_JWT`
//! still work, as aliases, for at least one release: a name earlier in
//! the list wins, so when both are set the new one is used. A variable
//! set to blanks counts as unset.
//!
//! These stay outside [`crate::ENV_VAR_NAMES`]: their readers own them
//! (the model provider, the node's generation proxy, the session JWT),
//! and read them through [`gateway_var`] so every reader takes the same
//! names in the same order.

/// The gateway's base URL: the new name, then the old.
pub const GATEWAY_URL: [&str; 2] = ["AURA_GATEWAY_URL", "AURA_ROUTER_URL"];

/// The gateway's base URL when neither [`GATEWAY_URL`] name is set.
pub const DEFAULT_GATEWAY_URL: &str = "https://aura-router.onrender.com";

/// The JWT a terminal or CLI session signs in to the gateway with: the
/// new name, then the old.
pub const GATEWAY_JWT: [&str; 2] = ["AURA_GATEWAY_JWT", "AURA_ROUTER_JWT"];

/// The value of the first of `names` set in the process environment to
/// something other than blanks, trimmed.
#[must_use]
pub fn gateway_var(names: &[&str]) -> Option<String> {
    first_set(names, |name| std::env::var(name).ok())
}

/// The gateway's base URL: [`GATEWAY_URL`], else
/// [`DEFAULT_GATEWAY_URL`]. Every reader that talks to the gateway takes
/// it here, so they all reach the same one.
#[must_use]
pub fn gateway_url() -> String {
    gateway_var(&GATEWAY_URL).unwrap_or_else(|| DEFAULT_GATEWAY_URL.to_string())
}

/// The name of the first of `names` [`gateway_var`] would read, for
/// saying where a value came from.
#[must_use]
pub fn gateway_var_name(names: &[&'static str]) -> Option<&'static str> {
    names
        .iter()
        .copied()
        .find(|name| std::env::var(name).is_ok_and(|value| !value.trim().is_empty()))
}

/// The first of `names` that `lookup` gives a non-blank value for.
fn first_set(names: &[&str], lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
    names.iter().find_map(|name| {
        lookup(name)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn read(set: &[(&str, &str)]) -> Option<String> {
        let env: HashMap<&str, &str> = set.iter().copied().collect();
        first_set(&GATEWAY_URL, |name| env.get(name).map(|v| (*v).to_string()))
    }

    #[test]
    fn the_new_name_wins_and_the_old_one_still_works() {
        assert_eq!(read(&[]), None);
        assert_eq!(
            read(&[("AURA_ROUTER_URL", "http://old")]).as_deref(),
            Some("http://old")
        );
        assert_eq!(
            read(&[("AURA_GATEWAY_URL", "http://new")]).as_deref(),
            Some("http://new")
        );
        assert_eq!(
            read(&[
                ("AURA_GATEWAY_URL", "http://new"),
                ("AURA_ROUTER_URL", "http://old")
            ])
            .as_deref(),
            Some("http://new")
        );
    }

    #[test]
    fn a_blank_value_counts_as_unset() {
        assert_eq!(
            read(&[
                ("AURA_GATEWAY_URL", "  "),
                ("AURA_ROUTER_URL", "http://old")
            ])
            .as_deref(),
            Some("http://old")
        );
        assert_eq!(
            read(&[("AURA_ROUTER_URL", " http://x ")]).as_deref(),
            Some("http://x")
        );
    }

    #[test]
    fn the_jwt_names_follow_the_same_order() {
        assert_eq!(GATEWAY_JWT, ["AURA_GATEWAY_JWT", "AURA_ROUTER_JWT"]);
    }
}
