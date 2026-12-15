//! [`DbConfig`]: where the database is and the pool's limits, from the env.

use crate::{DatabaseUrl, DbError};
use std::time::Duration;

/// The variable the connection string is read from.
pub const DATABASE_URL_ENV: &str = "DATABASE_URL";

/// The database and how the pool talks to it.
#[derive(Debug, Clone)]
pub struct DbConfig {
    pub url: DatabaseUrl,
    /// Most connections open at once (`AURA_DB_MAX_CONNECTIONS`, 10)
    pub max_connections: u32,
    /// Connections kept open while idle (`AURA_DB_MIN_CONNECTIONS`, 0)
    pub min_connections: u32,
    /// Longest a connect takes (`AURA_DB_CONNECT_TIMEOUT_SECS`, 10 s)
    pub connect_timeout: Duration,
    /// Longest a caller waits for a free connection
    /// (`AURA_DB_ACQUIRE_TIMEOUT_SECS`, 10 s)
    pub acquire_timeout: Duration,
    /// How long an idle connection is kept (`AURA_DB_IDLE_TIMEOUT_SECS`,
    /// 600 s)
    pub idle_timeout: Duration,
    /// Longest one statement runs, set on every connection
    /// (`AURA_DB_STATEMENT_TIMEOUT_MS`, 30 000 ms)
    pub statement_timeout: Duration,
}

impl DbConfig {
    /// The config with default limits for `url`.
    #[must_use]
    pub const fn new(url: DatabaseUrl) -> Self {
        Self {
            url,
            max_connections: 10,
            min_connections: 0,
            connect_timeout: Duration::from_secs(10),
            acquire_timeout: Duration::from_secs(10),
            idle_timeout: Duration::from_secs(600),
            statement_timeout: Duration::from_secs(30),
        }
    }

    /// The config from the process environment ([`Self::from_lookup`]).
    ///
    /// # Errors
    /// As [`Self::from_lookup`].
    pub fn from_env() -> Result<Option<Self>, DbError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// The config from variables looked up by name: `None` when
    /// `DATABASE_URL` is unset or empty.
    ///
    /// # Errors
    /// [`DbError::BadUrl`] for a connection string that isn't Postgres;
    /// [`DbError::Config`] for a limit that isn't a number in range.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Option<Self>, DbError> {
        let Some(raw) = get(DATABASE_URL_ENV).filter(|v| !v.trim().is_empty()) else {
            return Ok(None);
        };
        let mut config = Self::new(DatabaseUrl::parse(&raw)?);
        let number = |var: &'static str| -> Result<Option<u64>, DbError> {
            let Some(value) = get(var)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
            else {
                return Ok(None);
            };
            value.parse().map(Some).map_err(|_| DbError::Config {
                var,
                why: "must be a whole number".to_string(),
            })
        };
        let count = |var: &'static str, default: u32| -> Result<u32, DbError> {
            number(var)?.map_or(Ok(default), |n| {
                u32::try_from(n).map_err(|_| DbError::Config {
                    var,
                    why: "is too large".to_string(),
                })
            })
        };
        config.max_connections = count("AURA_DB_MAX_CONNECTIONS", config.max_connections)?;
        config.min_connections = count("AURA_DB_MIN_CONNECTIONS", config.min_connections)?;
        if config.max_connections == 0 {
            return Err(DbError::Config {
                var: "AURA_DB_MAX_CONNECTIONS",
                why: "must be at least 1".to_string(),
            });
        }
        if config.min_connections > config.max_connections {
            return Err(DbError::Config {
                var: "AURA_DB_MIN_CONNECTIONS",
                why: "must not be more than AURA_DB_MAX_CONNECTIONS".to_string(),
            });
        }
        let secs = |var, default: Duration| -> Result<Duration, DbError> {
            Ok(number(var)?.map_or(default, Duration::from_secs))
        };
        config.connect_timeout = secs("AURA_DB_CONNECT_TIMEOUT_SECS", config.connect_timeout)?;
        config.acquire_timeout = secs("AURA_DB_ACQUIRE_TIMEOUT_SECS", config.acquire_timeout)?;
        config.idle_timeout = secs("AURA_DB_IDLE_TIMEOUT_SECS", config.idle_timeout)?;
        config.statement_timeout = number("AURA_DB_STATEMENT_TIMEOUT_MS")?
            .map_or(config.statement_timeout, Duration::from_millis);
        Ok(Some(config))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn lookup(vars: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let vars: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        move |name| vars.get(name).cloned()
    }

    const URL: (&str, &str) = ("DATABASE_URL", "postgres://u:pw@127.0.0.1:5432/aura");

    #[test]
    fn no_url_is_no_config() {
        assert!(DbConfig::from_lookup(lookup(&[])).expect("ok").is_none());
        assert!(DbConfig::from_lookup(lookup(&[("DATABASE_URL", "  ")]))
            .expect("ok")
            .is_none());
    }

    #[test]
    fn defaults_hold_until_set() {
        let config = DbConfig::from_lookup(lookup(&[URL]))
            .expect("ok")
            .expect("some");
        assert_eq!(config.max_connections, 10);
        assert_eq!(config.connect_timeout, Duration::from_secs(10));
        assert_eq!(config.statement_timeout, Duration::from_secs(30));

        let config = DbConfig::from_lookup(lookup(&[
            URL,
            ("AURA_DB_MAX_CONNECTIONS", "4"),
            ("AURA_DB_MIN_CONNECTIONS", "1"),
            ("AURA_DB_CONNECT_TIMEOUT_SECS", "3"),
            ("AURA_DB_STATEMENT_TIMEOUT_MS", "1500"),
        ]))
        .expect("ok")
        .expect("some");
        assert_eq!((config.max_connections, config.min_connections), (4, 1));
        assert_eq!(config.connect_timeout, Duration::from_secs(3));
        assert_eq!(config.statement_timeout, Duration::from_millis(1500));
    }

    #[test]
    fn a_bad_limit_names_its_variable_not_the_url() {
        for (var, value) in [
            ("AURA_DB_MAX_CONNECTIONS", "lots"),
            ("AURA_DB_MAX_CONNECTIONS", "0"),
            ("AURA_DB_MIN_CONNECTIONS", "99"),
            ("AURA_DB_CONNECT_TIMEOUT_SECS", "-1"),
        ] {
            let err = DbConfig::from_lookup(lookup(&[URL, (var, value)])).expect_err(var);
            let text = err.to_string();
            assert!(text.contains(var), "{text}");
            assert!(!text.contains("pw"), "{text}");
        }
    }
}
