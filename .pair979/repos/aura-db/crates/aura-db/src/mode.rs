//! [`DbMode`]: how much of aura's state goes to Postgres
//! (`AURA_DB_MODE`, `docs/postgres-migration.md` section 8).

use crate::DbError;

/// The variable the mode is read from.
pub const DB_MODE_ENV: &str = "AURA_DB_MODE";

/// How much of aura's state goes to Postgres.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DbMode {
    /// Nothing: the local store only. Set `AURA_DB_MODE=off` for this.
    Off,
    /// A copy: everything is written locally as before and read only
    /// locally, and a background sync copies it to Postgres. The default
    /// when `AURA_DB_MODE` is unset.
    #[default]
    Shadow,
    /// [`Self::Shadow`], and the app's record reads come from Postgres
    /// for entries it has checked against the local store, falling back
    /// to local on any error. Everything is still written locally.
    Read,
    /// Postgres is the record's truth and the local store its write-ahead
    /// buffer: [`Self::Read`], and commits to an agent another writer
    /// holds, or that Postgres is ahead on, are refused. The app turns it
    /// on only after the copy verifies clean, and runs as [`Self::Read`]
    /// until then.
    Primary,
}

impl DbMode {
    /// Whether the background sync to Postgres runs.
    #[must_use]
    pub const fn syncs(self) -> bool {
        matches!(self, Self::Shadow | Self::Read | Self::Primary)
    }

    /// Whether record reads may come from Postgres.
    #[must_use]
    pub const fn reads(self) -> bool {
        matches!(self, Self::Read | Self::Primary)
    }

    /// Whether Postgres is the record's truth.
    #[must_use]
    pub const fn is_primary(self) -> bool {
        matches!(self, Self::Primary)
    }

    /// The mode's name, as `AURA_DB_MODE` spells it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Shadow => "shadow",
            Self::Read => "read",
            Self::Primary => "primary",
        }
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

    /// Whether the process set `AURA_DB_MODE` to a non-empty value. Unset
    /// is the default, [`Self::Shadow`], and is not explicit.
    #[must_use]
    pub fn is_set() -> bool {
        std::env::var(DB_MODE_ENV).is_ok_and(|value| !value.trim().is_empty())
    }

    /// The mode `value` names; unset or empty is [`Self::Shadow`].
    ///
    /// # Errors
    /// [`DbError::Config`] for anything that isn't `off`, `shadow`,
    /// `read` or `primary`.
    pub fn parse(value: Option<&str>) -> Result<Self, DbError> {
        match value.map(str::trim).unwrap_or_default() {
            "" => Ok(Self::Shadow),
            "off" => Ok(Self::Off),
            "shadow" => Ok(Self::Shadow),
            "read" => Ok(Self::Read),
            "primary" => Ok(Self::Primary),
            _ => Err(DbError::Config {
                var: DB_MODE_ENV,
                why: "must be off, shadow, read or primary".to_string(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_unless_another_mode_is_asked_for() {
        assert_eq!(DbMode::parse(None).unwrap(), DbMode::Shadow);
        assert_eq!(DbMode::parse(Some(" ")).unwrap(), DbMode::Shadow);
        assert_eq!(DbMode::parse(Some("off")).unwrap(), DbMode::Off);
        assert_eq!(DbMode::parse(Some("shadow")).unwrap(), DbMode::Shadow);
        assert_eq!(DbMode::parse(Some(" read ")).unwrap(), DbMode::Read);
        assert_eq!(DbMode::parse(Some("primary")).unwrap(), DbMode::Primary);
        assert_eq!(DbMode::default(), DbMode::Shadow);
    }

    #[test]
    fn what_each_mode_does() {
        let modes = [DbMode::Off, DbMode::Shadow, DbMode::Read, DbMode::Primary];
        assert_eq!(modes.map(DbMode::syncs), [false, true, true, true]);
        assert_eq!(modes.map(DbMode::reads), [false, false, true, true]);
        assert_eq!(modes.map(DbMode::is_primary), [false, false, false, true]);
        for mode in modes {
            assert_eq!(DbMode::parse(Some(mode.name())).unwrap(), mode);
        }
    }

    #[test]
    fn typos_are_refused_by_name() {
        for value in ["Primary", "Shadow", "on", "reads"] {
            let err = DbMode::parse(Some(value)).unwrap_err();
            assert!(err.to_string().starts_with("AURA_DB_MODE "), "{err}");
            assert!(
                err.to_string().contains("off, shadow, read or primary"),
                "{err}"
            );
        }
    }
}
