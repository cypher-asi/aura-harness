//! Database connection strings, held for the app alone: kept in memory,
//! never in the process environment, which every command the app starts
//! inherits (agents' shells, tool runs, the user's terminal).
//!
//! A connection string carries the database's user and password, so a
//! `DATABASE_URL` in an agent's shell would hand it the database.
//!
//! ## Which variables
//!
//! [`is_database_secret`]: `DATABASE_URL`, any name ending in
//! `_DATABASE_URL`, and the `AURA_DB_*_URL` ones (`AURA_DB_TEST_URL`,
//! `AURA_DB_TEST_ADMIN_URL`). The pool's limits and `AURA_DB_MODE` hold no
//! secret and stay in the environment.
//!
//! ## Where they are looked for
//!
//! As every other variable is ([`super::load`]): the process environment
//! as the app started, then the working directory's nearest `.env`, then
//! `AURA_HOME/.env`; the first value found wins and is kept. Those in the
//! process environment are taken out of it at once.
//!
//! The app reads them with [`var`]. A command that starts the app itself
//! again is given them with [`restart_env`].

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use zeroize::Zeroizing;

/// The held connection strings, by name.
static HELD: Mutex<BTreeMap<String, Zeroizing<String>>> = Mutex::new(BTreeMap::new());

/// Whether `name` holds a database connection string, which is held by
/// the app and never exported.
#[must_use]
pub fn is_database_secret(name: &str) -> bool {
    name == "DATABASE_URL"
        || name.ends_with("_DATABASE_URL")
        || (name.starts_with("AURA_DB_") && name.ends_with("_URL"))
}

/// The variable `name` as the app sees it: a held connection string, or
/// else the process environment's value (all there is in a process that
/// never ran [`super::load`]). Use it wherever a database variable is
/// read (`aura_db::DbConfig::from_lookup`).
#[must_use]
pub fn var(name: &str) -> Option<String> {
    let held = is_database_secret(name)
        .then(|| held().get(name).map(|value| value.as_str().to_owned()))
        .flatten();
    held.or_else(|| std::env::var(name).ok())
}

/// The secrets the app holds out of its environment, as variables, for a
/// command that starts this app again (the desktop supervisor's child, a
/// restart): it takes them back out of its environment as it starts.
/// Never give them to any other command.
#[must_use]
pub fn restart_env() -> Vec<(String, Zeroizing<String>)> {
    let mut env: Vec<_> = held()
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    if let Some(token) = super::blob_token() {
        env.push((super::BLOB_READ_WRITE_TOKEN.to_owned(), token));
    }
    env
}

/// Move every connection string out of the process environment into the
/// held map, where a value already held stays. Runs where [`super::load`]
/// runs: at the top of `main`, before any threads start.
pub(super) fn take_from_process() {
    let names: Vec<_> = std::env::vars_os()
        .filter_map(|(name, _)| name.into_string().ok())
        .filter(|name| is_database_secret(name))
        .collect();
    for name in names {
        if let Ok(value) = std::env::var(&name) {
            hold(&name, &value);
        }
        std::env::remove_var(&name);
    }
}

/// Keep `value` for `name` unless one is held already: the first wins, as
/// in the environment.
pub(super) fn hold(name: &str, value: &str) {
    held()
        .entry(name.to_owned())
        .or_insert_with(|| Zeroizing::new(value.to_owned()));
}

/// Whether a value is held for `name`.
pub(super) fn is_held(name: &str) -> bool {
    held().contains_key(name)
}

fn held() -> std::sync::MutexGuard<'static, BTreeMap<String, Zeroizing<String>>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_strings_are_secrets_and_settings_are_not() {
        let cases = [
            ("DATABASE_URL", true),
            ("Z_BILLING_TEST_DATABASE_URL", true),
            ("AURA_DB_TEST_URL", true),
            ("AURA_DB_TEST_ADMIN_URL", true),
            ("AURA_DB_MODE", false),
            ("AURA_DB_MAX_CONNECTIONS", false),
            ("AURA_DB_STATEMENT_TIMEOUT_MS", false),
            ("BOXD_API_KEY", false),
            ("DATABASE_URL_FILE", false),
        ];
        for (name, secret) in cases {
            assert_eq!(is_database_secret(name), secret, "{name}");
        }
    }

    #[test]
    fn the_first_value_held_stays_and_var_reads_it() {
        let name = "AURA_DB_HELDTEST_A_URL";
        hold(name, "postgres://first@db/a");
        hold(name, "postgres://second@db/a");
        assert!(is_held(name));
        assert_eq!(var(name).as_deref(), Some("postgres://first@db/a"));
        assert!(restart_env().iter().any(|(held, _)| held == name));
    }
}
