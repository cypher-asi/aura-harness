//! Every SQL statement the crate sends, in one place, so a test can check
//! each one is scoped to its tenant (`tests` below).
//!
//! Query code uses only these constants: no other source file may hold a
//! SQL literal (checked too).

/// Tables whose rows belong to one org: a statement on one must filter or
/// bind `org_id`.
#[cfg(test)]
pub(crate) const TENANT_TABLES: &[&str] = &["orgs", "org_members"];

/// Set the transaction's tenant; lasts until it commits or rolls back.
pub(crate) const SET_TENANT: &str = "SELECT set_config('app.org_id', $1, true), \
                                     set_config('app.user_id', $2, true)";

/// Set the zOS id a first sign-in looks itself up by.
pub(crate) const SET_SIGNING_IN: &str = "SELECT set_config('app.zos_user_id', $1, true)";

/// A user by zOS id (identity, not org data: scoped by `users_self`).
pub(crate) const USER_BY_ZOS: &str = "SELECT user_id FROM users WHERE zos_user_id = $1";

/// A new user; nothing when the zOS id is taken (a concurrent sign-in).
pub(crate) const INSERT_USER: &str = "INSERT INTO users (user_id, zos_user_id) VALUES ($1, $2) \
                                      ON CONFLICT (zos_user_id) DO NOTHING RETURNING user_id";

/// A user's personal org: the first they own, found through their own
/// memberships.
pub(crate) const PERSONAL_ORG_OF: &str = "SELECT org_id FROM org_members \
     WHERE user_id = $1 AND role = 'owner' ORDER BY created_at LIMIT 1";

/// A new org.
pub(crate) const INSERT_ORG: &str = "INSERT INTO orgs (org_id, name, personal) VALUES ($1, $2, $3)";

/// A new member of an org.
pub(crate) const INSERT_MEMBER: &str =
    "INSERT INTO org_members (org_id, user_id, role) VALUES ($1, $2, $3)";

/// The current org.
pub(crate) const ORG: &str = "SELECT org_id, name, personal FROM orgs WHERE org_id = $1";

/// The current org's members.
pub(crate) const MEMBERS: &str =
    "SELECT user_id, role FROM org_members WHERE org_id = $1 ORDER BY created_at, user_id";

/// The server's version.
pub(crate) const VERSION: &str = "SELECT version()";

/// Set on every new connection, followed by the limit in milliseconds.
pub(crate) const STATEMENT_TIMEOUT: &str = "SET statement_timeout = ";

/// Whether the connected role skips row-level security.
pub(crate) const BYPASSES_RLS: &str =
    "SELECT rolsuper OR rolbypassrls FROM pg_roles WHERE rolname = current_user";

/// Every statement, by name, for the tenancy test.
#[cfg(test)]
pub(crate) const ALL: &[(&str, &str)] = &[
    ("SET_TENANT", SET_TENANT),
    ("SET_SIGNING_IN", SET_SIGNING_IN),
    ("USER_BY_ZOS", USER_BY_ZOS),
    ("INSERT_USER", INSERT_USER),
    ("PERSONAL_ORG_OF", PERSONAL_ORG_OF),
    ("INSERT_ORG", INSERT_ORG),
    ("INSERT_MEMBER", INSERT_MEMBER),
    ("ORG", ORG),
    ("MEMBERS", MEMBERS),
    ("BYPASSES_RLS", BYPASSES_RLS),
    ("VERSION", VERSION),
    ("STATEMENT_TIMEOUT", STATEMENT_TIMEOUT),
];

/// Statements on a tenant table that may go without an `org_id` filter,
/// each with why. A sign-in finds its personal org before it has a
/// tenant; `users_self` and `org_members_tenant` still limit it to the
/// user's own rows.
#[cfg(test)]
const UNSCOPED_ALLOWED: &[(&str, &str)] = &[(
    "PERSONAL_ORG_OF",
    "a sign-in's lookup of its own memberships, by user_id",
)];

#[cfg(test)]
mod tests {
    use super::*;

    /// The words of `sql`, lowercased, without punctuation.
    fn words(sql: &str) -> Vec<String> {
        sql.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    }

    /// Whether `sql` filters or binds `org_id`: `org_id = $n` in its
    /// condition, or `org_id` among the columns it inserts.
    fn scoped(sql: &str) -> bool {
        let lower = sql.to_lowercase();
        let filtered = lower
            .match_indices("org_id = $")
            .any(|(at, _)| lower[..at].contains("where"));
        let inserted = lower.starts_with("insert into")
            && lower
                .split_once('(')
                .and_then(|(_, rest)| rest.split_once(')'))
                .is_some_and(|(columns, _)| columns.split(',').any(|c| c.trim() == "org_id"));
        filtered || inserted
    }

    #[test]
    fn every_statement_on_a_tenant_table_is_scoped_by_org() {
        let mut unscoped = Vec::new();
        for (name, sql) in ALL {
            let touches = words(sql)
                .iter()
                .any(|w| TENANT_TABLES.contains(&w.as_str()));
            let allowed = UNSCOPED_ALLOWED.iter().any(|(n, _)| n == name);
            if touches && !scoped(sql) && !allowed {
                unscoped.push(*name);
            }
        }
        assert!(
            unscoped.is_empty(),
            "statements on tenant tables without an org_id filter: {unscoped:?}"
        );
    }

    #[test]
    fn the_check_catches_a_statement_without_its_filter() {
        assert!(!scoped("SELECT user_id FROM org_members ORDER BY user_id"));
        assert!(!scoped("UPDATE orgs SET name = $2"));
        assert!(!scoped(
            "INSERT INTO org_members (user_id, role) VALUES ($1, $2)"
        ));
        assert!(scoped(MEMBERS));
        assert!(scoped(INSERT_MEMBER));
    }

    #[test]
    fn every_allowed_exception_is_a_real_statement() {
        for (name, why) in UNSCOPED_ALLOWED {
            assert!(ALL.iter().any(|(n, _)| n == name), "{name}");
            assert!(!why.is_empty());
        }
    }

    #[test]
    fn no_other_source_file_holds_sql() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = Vec::new();
        let mut dirs = vec![src];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).expect("src") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    dirs.push(path);
                    continue;
                }
                if path.file_name().is_some_and(|n| n == "queries.rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).expect("read");
                for keyword in ["\"SELECT ", "\"INSERT ", "\"UPDATE ", "\"DELETE ", "\"SET "] {
                    if text.contains(keyword) {
                        found.push(format!("{} has {keyword}", path.display()));
                    }
                }
            }
        }
        assert!(found.is_empty(), "SQL outside queries.rs: {found:?}");
    }
}
