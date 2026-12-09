//! [`DatabaseUrl`]: the connection string, parsed and never printed whole.

use crate::DbError;
use sqlx::postgres::PgConnectOptions;
use std::fmt;
use std::str::FromStr;

/// A Postgres connection string. Its `Debug` and `Display` show only
/// [`Self::redacted`]: scheme, host, port and database, with the user and
/// password masked.
#[derive(Clone)]
pub struct DatabaseUrl {
    options: PgConnectOptions,
    redacted: String,
}

impl DatabaseUrl {
    /// Parse `raw`.
    ///
    /// # Errors
    /// [`DbError::BadUrl`] when it is not a `postgres://` or
    /// `postgresql://` connection string; the error never repeats it.
    pub fn parse(raw: &str) -> Result<Self, DbError> {
        let raw = raw.trim();
        let Some((scheme, rest)) = raw.split_once("://") else {
            return Err(bad(
                "it has no scheme (expected postgres:// or postgresql://)",
            ));
        };
        if !matches!(scheme, "postgres" | "postgresql") {
            return Err(bad("its scheme is not postgres:// or postgresql://"));
        }
        let options =
            PgConnectOptions::from_str(raw).map_err(|_| bad("sqlx could not parse it"))?;
        Ok(Self {
            redacted: redact(scheme, rest),
            options,
        })
    }

    /// `postgres://***@host:5432/db`: what to show of it.
    #[must_use]
    pub fn redacted(&self) -> &str {
        &self.redacted
    }

    pub(crate) fn options(&self) -> PgConnectOptions {
        self.options.clone()
    }
}

fn bad(why: &str) -> DbError {
    DbError::BadUrl {
        why: why.to_string(),
    }
}

/// `scheme://***@host:port/db` from `rest` (what follows `://`): the
/// user info masked, the query string (which may hold a password) dropped.
fn redact(scheme: &str, rest: &str) -> String {
    let without_query = rest.split(['?', '#']).next().unwrap_or_default();
    let host_and_db = match without_query.rsplit_once('@') {
        Some((_, after)) => format!("***@{after}"),
        None => without_query.to_string(),
    };
    format!("{scheme}://{host_and_db}")
}

impl fmt::Display for DatabaseUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.redacted)
    }
}

impl fmt::Debug for DatabaseUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DatabaseUrl({})", self.redacted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "pscale_pw_s3cr3t";

    #[test]
    fn the_user_and_password_never_print() {
        let raw = format!(
            "postgresql://aura_user:{SECRET}@aws.connect.psdb.cloud:5432/aura?sslmode=verify-full"
        );
        let url = DatabaseUrl::parse(&raw).expect("a PlanetScale URL parses");
        for shown in [
            url.to_string(),
            format!("{url:?}"),
            url.redacted().to_string(),
        ] {
            assert!(!shown.contains(SECRET), "{shown}");
            assert!(!shown.contains("aura_user"), "{shown}");
        }
        assert_eq!(
            url.redacted(),
            "postgresql://***@aws.connect.psdb.cloud:5432/aura"
        );
    }

    #[test]
    fn a_password_in_the_query_is_dropped_too() {
        let url = DatabaseUrl::parse(&format!("postgres://localhost/aura?password={SECRET}"))
            .expect("parses");
        assert_eq!(url.redacted(), "postgres://localhost/aura");
    }

    #[test]
    fn a_local_url_parses() {
        let url = DatabaseUrl::parse("postgres://aura:aura@127.0.0.1:5432/aura").expect("parses");
        assert_eq!(url.redacted(), "postgres://***@127.0.0.1:5432/aura");
    }

    /// Neon's `DATABASE_URL`, as its Vercel integration sets it: the
    /// pooled host, TLS required, and `channel_binding`, which sqlx
    /// ignores (it signs in with SCRAM, inside the TLS).
    #[test]
    fn a_neon_pooled_url_parses_with_tls_required() {
        let url = DatabaseUrl::parse(&format!(
            "postgresql://neondb_owner:{SECRET}@ep-cool-name-a1b2c3d4-pooler.us-east-1.aws.neon.tech/neondb?sslmode=require&channel_binding=require"
        ))
        .expect("a Neon URL parses");
        let options = url.options();
        assert_eq!(
            options.get_host(),
            "ep-cool-name-a1b2c3d4-pooler.us-east-1.aws.neon.tech"
        );
        assert_eq!(options.get_database(), Some("neondb"));
        assert!(matches!(
            options.get_ssl_mode(),
            sqlx::postgres::PgSslMode::Require
        ));
        assert_eq!(
            url.redacted(),
            "postgresql://***@ep-cool-name-a1b2c3d4-pooler.us-east-1.aws.neon.tech/neondb"
        );
    }

    #[test]
    fn a_bad_url_is_refused_without_repeating_it() {
        for raw in [
            format!("mysql://u:{SECRET}@h/db"),
            format!("u:{SECRET}@h/db"),
            format!("postgres://u:{SECRET}@h:notaport/db"),
        ] {
            let err = DatabaseUrl::parse(&raw).expect_err(&raw[..5]);
            assert!(matches!(err, DbError::BadUrl { .. }), "{err:?}");
            assert!(!err.to_string().contains(SECRET), "{err}");
        }
    }
}
