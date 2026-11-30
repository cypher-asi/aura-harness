//! [`DbMode`]: how much of aura's state goes to Postgres
//! (`AURA_DB_MODE`, `docs/postgres-migration.md` section 8).

use crate::DbError;

/// The variable the mode is read from.
pub const DB_MODE_ENV: &str = "AURA_DB_MODE";

/// How much of aura's state goes to Postgres.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DbMode {
    /// Nothing: the local store only. The default.
    #[default]
    Off,
    /// A copy: everything is written locally as before and read only
    /// locally, and a background sync copies it to Postgres.
    Shadow,
    /// [`Self::Shadow`], and the app's record reads come from Postgres
    /// for entries it has checked against the local store, falling back
    /// to local on any error. Everything is still written locally.
    Read,
}

impl DbMode {
    /// Whether the background sync to Postgres runs.
    #[must_use]
    pub const fn syncs(self) -> bool {
        matches!(self, Self::Shadow | Self::Read)
    }

    /// Whether record reads may come from Postgres.
    #[must_use]
    pub const fn reads(self) -> bool {
        matches!(self, Self::Read)
    }
}

impl DbMode {
    /// The mode from the process environment.
    ///
    /// # Errors
    /// As [`Self::parse`].
    pub fn from_env() -> Result<Self, DbError> {
        Self::parse(std::env::var(DB_MODE_ENV).ok().as_deref())
    }

    /// The mode `value` names; unset or empty is [`Self::Off`].
    ///
    /// # Errors
    /// [`DbError::Config`] for `primary` (not built yet) and anything
    /// else that isn't `off`, `shadow` or `read`.
    pub fn parse(value: Option<&str>) -> Result<Self, DbError> {
        match value.map(str::trim).unwrap_or_default() {
            "" | "off" => Ok(Self::Off),
            "shadow" => Ok(Self::Shadow),
            "read" => Ok(Self::Read),
            "primary" => Err(DbError::Config {
                var: DB_MODE_ENV,
                why: "primary is not built yet; use off, shadow or read".to_string(),
            }),
            _ => Err(DbError::Config {
                var: DB_MODE_ENV,
                why: "must be off, shadow or read".to_string(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_unless_shadow_is_asked_for() {
        assert_eq!(DbMode::parse(None).unwrap(), DbMode::Off);
        assert_eq!(DbMode::parse(Some(" ")).unwrap(), DbMode::Off);
        assert_eq!(DbMode::parse(Some("off")).unwrap(), DbMode::Off);
        assert_eq!(DbMode::parse(Some("shadow")).unwrap(), DbMode::Shadow);
        assert_eq!(DbMode::parse(Some(" read ")).unwrap(), DbMode::Read);
        assert_eq!(DbMode::default(), DbMode::Off);
    }

    #[test]
    fn read_syncs_too_and_only_read_reads() {
        let modes = [DbMode::Off, DbMode::Shadow, DbMode::Read];
        assert_eq!(modes.map(DbMode::syncs), [false, true, true]);
        assert_eq!(modes.map(DbMode::reads), [false, false, true]);
    }

    #[test]
    fn primary_and_typos_are_refused_by_name() {
        for value in ["primary", "Shadow", "on", "reads"] {
            let err = DbMode::parse(Some(value)).unwrap_err();
            assert!(err.to_string().starts_with("AURA_DB_MODE "), "{err}");
            assert!(err.to_string().contains("off, shadow or read"), "{err}");
        }
    }
}
