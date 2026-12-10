//! Every SQL statement the crate sends, in one place, so a test can check
//! each one is scoped to its tenant (`tests` below).
//!
//! Query code uses only these constants: no other source file may hold a
//! SQL literal (checked too).

/// Tables whose rows belong to one org: a statement on one must filter or
/// bind `org_id`.
#[cfg(test)]
pub(crate) const TENANT_TABLES: &[&str] = &[
    "orgs",
    "org_members",
    "agent_heads",
    "record_entries",
    "keyed_rows",
    "blobs",
];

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

/// An agent's head row, made empty the first time.
pub(crate) const ENSURE_HEAD: &str = "INSERT INTO agent_heads (org_id, user_id, agent_id) \
     VALUES ($1, $2, $3) ON CONFLICT (org_id, agent_id) DO NOTHING";

/// Take or renew the writer lease for `$4` seconds: free, already this
/// writer's, or lapsed. Returns the head when taken.
pub(crate) const ACQUIRE_WRITER: &str = "UPDATE agent_heads \
     SET writer_id = $3, lease_until = now() + make_interval(secs => $4), updated_at = now() \
     WHERE org_id = $1 AND agent_id = $2 \
       AND (writer_id IS NULL OR writer_id = $3 OR lease_until <= now()) \
     RETURNING head_seq";

/// Give the lease back, if this writer holds it.
pub(crate) const RELEASE_WRITER: &str = "UPDATE agent_heads \
     SET writer_id = NULL, lease_until = NULL, updated_at = now() \
     WHERE org_id = $1 AND agent_id = $2 AND writer_id = $3";

/// The head, locked until the transaction ends, and whether `$3` holds a
/// live lease on it.
pub(crate) const LOCK_HEAD: &str = "SELECT head_seq, head_hash, \
     (writer_id = $3 AND lease_until > now()) AS writing \
     FROM agent_heads WHERE org_id = $1 AND agent_id = $2 FOR UPDATE";

/// The hashes of the entries already in `$3..=$4`.
pub(crate) const ENTRY_HASHES: &str = "SELECT seq, tx_hash FROM record_entries \
     WHERE org_id = $1 AND agent_id = $2 AND seq BETWEEN $3 AND $4 ORDER BY seq";

/// A batch of entries, in one statement.
pub(crate) const INSERT_ENTRIES: &str = "INSERT INTO record_entries \
     (org_id, user_id, agent_id, seq, tx_hash, prev_hash, kind, body) \
     SELECT $1, $2, $3, t.seq, t.tx_hash, t.prev_hash, t.kind, t.body \
     FROM UNNEST($4::bigint[], $5::bytea[], $6::bytea[], $7::smallint[], $8::bytea[]) \
       AS t(seq, tx_hash, prev_hash, kind, body)";

/// Move the head to the batch's last entry.
pub(crate) const MOVE_HEAD: &str = "UPDATE agent_heads \
     SET head_seq = $3, head_hash = $4, updated_at = now() \
     WHERE org_id = $1 AND agent_id = $2";

/// The head.
pub(crate) const HEAD: &str =
    "SELECT head_seq, head_hash FROM agent_heads WHERE org_id = $1 AND agent_id = $2";

/// Every head of the org, by agent id.
pub(crate) const HEADS: &str = "SELECT agent_id, head_seq, head_hash FROM agent_heads \
     WHERE org_id = $1 ORDER BY agent_id";

/// Up to `$4` entries from `$3`, in seq order.
pub(crate) const SCAN: &str = "SELECT seq, tx_hash, prev_hash, kind, body FROM record_entries \
     WHERE org_id = $1 AND agent_id = $2 AND seq >= $3 ORDER BY seq LIMIT $4";

/// One writer's rows of one kind: key and digest, by key.
pub(crate) const KEYED_DIGESTS: &str = "SELECT row_key, digest FROM keyed_rows \
     WHERE org_id = $1 AND writer_id = $2 AND kind = $3 ORDER BY row_key";

/// One writer's rows of one kind, whole, by key.
pub(crate) const KEYED_ROWS: &str = "SELECT row_key, digest, body FROM keyed_rows \
     WHERE org_id = $1 AND writer_id = $2 AND kind = $3 ORDER BY row_key";

/// Put rows of one kind for one writer, replacing those with the same key.
pub(crate) const PUT_KEYED: &str = "INSERT INTO keyed_rows \
     (org_id, user_id, writer_id, kind, row_key, digest, body) \
     SELECT $1, $2, $3, $4, t.row_key, t.digest, t.body \
     FROM UNNEST($5::bytea[], $6::bytea[], $7::bytea[]) AS t(row_key, digest, body) \
     ON CONFLICT (org_id, writer_id, kind, row_key) DO UPDATE \
     SET user_id = EXCLUDED.user_id, digest = EXCLUDED.digest, body = EXCLUDED.body, \
         updated_at = now()";

/// Delete rows of one kind for one writer, by key.
pub(crate) const DELETE_KEYED: &str = "DELETE FROM keyed_rows \
     WHERE org_id = $1 AND writer_id = $2 AND kind = $3 AND row_key = ANY($4::bytea[])";

/// One writer's blob chunks of one kind: hash, index and digest, no bodies.
pub(crate) const BLOB_CHUNK_IDS: &str = "SELECT hash, chunk, digest FROM blobs \
     WHERE org_id = $1 AND writer_id = $2 AND kind = $3 ORDER BY hash, chunk";

/// One blob chunk's sealed body.
pub(crate) const BLOB_CHUNK_BODY: &str = "SELECT body FROM blobs \
     WHERE org_id = $1 AND writer_id = $2 AND kind = $3 AND hash = $4 AND chunk = $5";

/// Put one blob chunk, replacing one with the same hash and index.
pub(crate) const PUT_BLOB_CHUNK: &str = "INSERT INTO blobs \
     (org_id, user_id, writer_id, kind, hash, chunk, digest, body) \
     VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
     ON CONFLICT (org_id, writer_id, kind, hash, chunk) DO UPDATE \
     SET user_id = EXCLUDED.user_id, digest = EXCLUDED.digest, body = EXCLUDED.body";

/// Delete every chunk of one writer's blobs of one kind, by hash.
pub(crate) const DELETE_BLOBS: &str = "DELETE FROM blobs \
     WHERE org_id = $1 AND writer_id = $2 AND kind = $3 AND hash = ANY($4::bytea[])";

/// The server's version.
pub(crate) const VERSION: &str = "SELECT version()";

/// Set on every new connection, followed by the limit in milliseconds.
pub(crate) const STATEMENT_TIMEOUT: &str = "SET statement_timeout = ";

/// Whether the connected role skips row-level security.
pub(crate) const BYPASSES_RLS: &str =
    "SELECT rolsuper OR rolbypassrls FROM pg_roles WHERE rolname = current_user";

/// Whether sqlx's migration table exists (in the search path).
pub(crate) const MIGRATIONS_TABLE_EXISTS: &str =
    "SELECT to_regclass('_sqlx_migrations') IS NOT NULL";

/// The migrations applied successfully, with their checksums.
pub(crate) const APPLIED_MIGRATIONS: &str =
    "SELECT version, checksum FROM _sqlx_migrations WHERE success";

/// The lock every serialized migration run holds until it commits.
pub(crate) const MIGRATION_LOCK: &str = "SELECT pg_advisory_xact_lock($1)";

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
    ("ENSURE_HEAD", ENSURE_HEAD),
    ("ACQUIRE_WRITER", ACQUIRE_WRITER),
    ("RELEASE_WRITER", RELEASE_WRITER),
    ("LOCK_HEAD", LOCK_HEAD),
    ("ENTRY_HASHES", ENTRY_HASHES),
    ("INSERT_ENTRIES", INSERT_ENTRIES),
    ("MOVE_HEAD", MOVE_HEAD),
    ("HEAD", HEAD),
    ("HEADS", HEADS),
    ("SCAN", SCAN),
    ("KEYED_DIGESTS", KEYED_DIGESTS),
    ("KEYED_ROWS", KEYED_ROWS),
    ("PUT_KEYED", PUT_KEYED),
    ("DELETE_KEYED", DELETE_KEYED),
    ("BLOB_CHUNK_IDS", BLOB_CHUNK_IDS),
    ("BLOB_CHUNK_BODY", BLOB_CHUNK_BODY),
    ("PUT_BLOB_CHUNK", PUT_BLOB_CHUNK),
    ("DELETE_BLOBS", DELETE_BLOBS),
    ("VERSION", VERSION),
    ("STATEMENT_TIMEOUT", STATEMENT_TIMEOUT),
    ("MIGRATIONS_TABLE_EXISTS", MIGRATIONS_TABLE_EXISTS),
    ("APPLIED_MIGRATIONS", APPLIED_MIGRATIONS),
    ("MIGRATION_LOCK", MIGRATION_LOCK),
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
