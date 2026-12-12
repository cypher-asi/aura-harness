//! The environment variables that point the harness at the Aura gateway.
//!
//! The gateway lives in this repo as `aura-gateway` (`docs/monorepo.md`,
//! decision D5) and is served at [`DEFAULT_GATEWAY_URL`]. The harness
//! reads its URL from `AURA_GATEWAY_URL` and the session's JWT from
//! `AURA_GATEWAY_JWT`. A variable set to blanks counts as unset.
//!
//! These stay outside [`crate::ENV_VAR_NAMES`]: their readers own them
//! (the model provider, the node's generation proxy, the session JWT),
//! and read them through [`gateway_var`] so every reader takes the same
//! names.

/// The gateway's base URL.
pub const GATEWAY_URL: [&str; 1] = ["AURA_GATEWAY_URL"];

/// The gateway's base URL when [`GATEWAY_URL`] is not set.
pub const DEFAULT_GATEWAY_URL: &str = "https://gateway.aura.ai";

/// The JWT a terminal or CLI session signs in to the gateway with.
pub const GATEWAY_JWT: [&str; 1] = ["AURA_GATEWAY_JWT"];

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

    fn read(names: &[&str], set: &[(&str, &str)]) -> Option<String> {
        let env: HashMap<&str, &str> = set.iter().copied().collect();
        first_set(names, |name| env.get(name).map(|v| (*v).to_string()))
    }

    #[test]
    fn the_gateway_names_are_read() {
        assert_eq!(GATEWAY_URL, ["AURA_GATEWAY_URL"]);
        assert_eq!(GATEWAY_JWT, ["AURA_GATEWAY_JWT"]);
        assert_eq!(read(&GATEWAY_URL, &[]), None);
        assert_eq!(
            read(&GATEWAY_URL, &[("AURA_GATEWAY_URL", "http://gw")]).as_deref(),
            Some("http://gw")
        );
        assert_eq!(
            read(&GATEWAY_JWT, &[("AURA_GATEWAY_JWT", "token")]).as_deref(),
            Some("token")
        );
    }

    #[test]
    fn a_blank_value_counts_as_unset() {
        assert_eq!(read(&GATEWAY_URL, &[("AURA_GATEWAY_URL", "  ")]), None);
        assert_eq!(
            read(&GATEWAY_URL, &[("AURA_GATEWAY_URL", " http://x ")]).as_deref(),
            Some("http://x")
        );
    }

    #[test]
    fn the_default_is_gateway_aura_ai() {
        assert_eq!(DEFAULT_GATEWAY_URL, "https://gateway.aura.ai");
    }
}
