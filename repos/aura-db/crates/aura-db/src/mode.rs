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
    /// else that isn't `off` or `shadow`.
    pub fn parse(value: Option<&str>) -> Result<Self, DbError> {
        match value.map(str::trim).unwrap_or_default() {
            "" | "off" => Ok(Self::Off),
            "shadow" => Ok(Self::Shadow),
            "primary" => Err(DbError::Config {
                var: DB_MODE_ENV,
                why: "primary is not built yet; use shadow or off".to_string(),
            }),
            _ => Err(DbError::Config {
                var: DB_MODE_ENV,
                why: "must be off or shadow".to_string(),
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
        assert_eq!(DbMode::default(), DbMode::Off);
    }

    #[test]
    fn primary_and_typos_are_refused_by_name() {
        for value in ["primary", "Shadow", "on"] {
            let err = DbMode::parse(Some(value)).unwrap_err();
            assert!(err.to_string().starts_with("AURA_DB_MODE "), "{err}");
        }
    }
}
