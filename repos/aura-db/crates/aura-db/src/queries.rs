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
    "note_libraries",
    "note_files",
    "note_objects",
    "runner_grants",
    "runner_bindings",
    "agent_grants",
    "account_vms",
    "vm_slot_grants",
    "agent_bindings",
    "fleet_channels",
    "fleet_versions",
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

/// The user's note libraries, by name.
pub(crate) const NOTE_LIBRARIES: &str = "SELECT library_id, name, \
     (extract(epoch FROM created_at) * 1000)::bigint FROM note_libraries \
     WHERE org_id = $1 AND user_id = $2 ORDER BY name";

/// A new note library; nothing when the name is taken.
pub(crate) const INSERT_NOTE_LIBRARY: &str = "INSERT INTO note_libraries \
     (org_id, user_id, library_id, name) VALUES ($1, $2, $3, $4) \
     ON CONFLICT (org_id, user_id, name) DO NOTHING RETURNING library_id";

/// A note library by name.
pub(crate) const NOTE_LIBRARY_NAMED: &str = "SELECT library_id, name, \
     (extract(epoch FROM created_at) * 1000)::bigint FROM note_libraries \
     WHERE org_id = $1 AND user_id = $2 AND name = $3";

/// Whether a note library is the user's.
pub(crate) const NOTE_LIBRARY_SEQ: &str = "SELECT seq FROM note_libraries \
     WHERE org_id = $1 AND user_id = $2 AND library_id = $3";

/// A note library's commit number, locked until the transaction ends, so
/// commits to it run one at a time.
pub(crate) const LOCK_NOTE_LIBRARY: &str = "SELECT seq FROM note_libraries \
     WHERE org_id = $1 AND user_id = $2 AND library_id = $3 FOR UPDATE";

/// Move a note library's commit number.
pub(crate) const MOVE_NOTE_LIBRARY: &str = "UPDATE note_libraries SET seq = $4 \
     WHERE org_id = $1 AND user_id = $2 AND library_id = $3";

/// Up to `$5` of a library's files written after commit `$4`, oldest first.
pub(crate) const NOTE_CHANGES: &str = "SELECT path, sha256, size, version, seq, \
     (extract(epoch FROM updated_at) * 1000)::bigint FROM note_files \
     WHERE org_id = $1 AND user_id = $2 AND library_id = $3 AND seq > $4 \
     ORDER BY seq LIMIT $5";

/// The files of a library at these paths.
pub(crate) const NOTE_FILES_AT: &str = "SELECT path, sha256, size, version, seq, \
     (extract(epoch FROM updated_at) * 1000)::bigint FROM note_files \
     WHERE org_id = $1 AND user_id = $2 AND library_id = $3 AND path = ANY($4::text[])";

/// Write files of a library, replacing those at the same paths.
pub(crate) const PUT_NOTE_FILES: &str = "INSERT INTO note_files \
     (org_id, user_id, library_id, path, version, sha256, size, seq) \
     SELECT $1, $2, $3, t.path, t.version, t.sha256, t.size, t.seq \
     FROM UNNEST($4::text[], $5::integer[], $6::text[], $7::bigint[], $8::bigint[]) \
       AS t(path, version, sha256, size, seq) \
     ON CONFLICT (org_id, user_id, library_id, path) DO UPDATE \
     SET version = EXCLUDED.version, sha256 = EXCLUDED.sha256, size = EXCLUDED.size, \
         seq = EXCLUDED.seq, updated_at = now()";

/// The stored objects among these hashes, share-locked so no sweep takes
/// them before the transaction ends.
pub(crate) const LOCK_STORED_NOTE_OBJECTS: &str = "SELECT sha256, size FROM note_objects \
     WHERE org_id = $1 AND user_id = $2 AND sha256 = ANY($3::text[]) AND stored \
     FOR SHARE";

/// The stored objects among these hashes.
pub(crate) const STORED_NOTE_OBJECTS: &str = "SELECT sha256, size FROM note_objects \
     WHERE org_id = $1 AND user_id = $2 AND sha256 = ANY($3::text[]) AND stored";

/// An object about to be sent: made, or its touch moved to now. Returns
/// whether it is stored already.
pub(crate) const TOUCH_NOTE_OBJECT: &str = "INSERT INTO note_objects \
     (org_id, user_id, sha256, size) VALUES ($1, $2, $3, $4) \
     ON CONFLICT (org_id, user_id, sha256) DO UPDATE SET touched_at = now() \
     RETURNING stored";

/// An object whose bytes are in Blob now.
pub(crate) const MARK_NOTE_OBJECT_STORED: &str = "UPDATE note_objects \
     SET stored = true, touched_at = now() \
     WHERE org_id = $1 AND user_id = $2 AND sha256 = $3";

/// The bytes of the user's stored objects.
pub(crate) const NOTE_BYTES_USED: &str = "SELECT coalesce(sum(size), 0)::bigint \
     FROM note_objects WHERE org_id = $1 AND user_id = $2 AND stored";

/// Up to `$4` objects no file uses that weren't touched for `$3` seconds,
/// locked; those another transaction holds are skipped.
pub(crate) const SWEEP_NOTE_OBJECTS: &str = "SELECT o.sha256 FROM note_objects o \
     WHERE o.org_id = $1 AND o.user_id = $2 \
       AND o.touched_at < now() - make_interval(secs => $3) \
       AND NOT EXISTS (SELECT 1 FROM note_files f \
         WHERE f.org_id = $1 AND f.user_id = $2 AND f.sha256 = o.sha256) \
     ORDER BY o.touched_at LIMIT $4 FOR UPDATE OF o SKIP LOCKED";

/// Forget objects by hash.
pub(crate) const DELETE_NOTE_OBJECTS: &str = "DELETE FROM note_objects \
     WHERE org_id = $1 AND user_id = $2 AND sha256 = ANY($3::text[])";

/// Objects whose bytes may be gone: they read as missing until sent again.
pub(crate) const UNSTORE_NOTE_OBJECTS: &str = "UPDATE note_objects SET stored = false \
     WHERE org_id = $1 AND user_id = $2 AND sha256 = ANY($3::text[])";

/// Approved capacity and any permanent assignments for this account and build.
pub(crate) const RUNNER_SLOTS: &str =
    "SELECT g.nonce, g.owner_login, g.target, g.snapshot, b.repo_id, b.repo_name \
     FROM runner_grants g LEFT JOIN runner_bindings b USING (org_id, user_id, nonce) \
     WHERE g.org_id = $1 AND g.user_id = $2 AND g.github_id = $3 AND g.release_sha = $4 \
       AND g.enabled ORDER BY g.nonce";

/// Recheck every approval pin and let the unique constraints choose one winner.
pub(crate) const BIND_RUNNER: &str = "INSERT INTO runner_bindings \
     (org_id, user_id, nonce, github_id, owner_login, target, release_sha, snapshot, repo_id, repo_name) \
     SELECT org_id, user_id, nonce, github_id, owner_login, target, release_sha, snapshot, $9, $10 \
     FROM runner_grants \
     WHERE org_id = $1 AND user_id = $2 AND nonce = $3 AND github_id = $4 AND owner_login = $5 \
       AND target = $6 AND release_sha = $7 AND snapshot = $8 AND enabled \
     ON CONFLICT DO NOTHING";

/// Runner policy must not depend on obsolete agent grants.
pub(crate) const FLEET_PINS: &str = "SELECT DISTINCT release_sha FROM runner_grants \
    WHERE org_id = $1 AND user_id = $2 AND enabled AND github_id = $3 LIMIT 2";

pub(crate) const FLEET_CHANNEL: &str = "SELECT holder, instance_id, enabled FROM fleet_channels \
    WHERE org_id = $1 AND user_id = $2 AND pin = $3";
pub(crate) const FLEET_VERSIONS: &str = "SELECT machine, build, digest FROM fleet_versions \
    WHERE org_id = $1 AND user_id = $2 AND pin = $3";
pub(crate) const RECORD_VERSION: &str = "INSERT INTO fleet_versions \
    (org_id, user_id, pin, machine, build, digest) \
    SELECT org_id, user_id, pin, $4, $5, $6 FROM fleet_channels \
    WHERE org_id = $1 AND user_id = $2 AND pin = $3 AND holder = $7 AND instance_id = $8 \
    AND enabled ON CONFLICT DO NOTHING";

// Historical channel launches stored a policy ID rather than the binary digest.
pub(crate) const VM_GRANTS: &str =
    "SELECT ordinal FROM vm_slot_grants WHERE org_id = $1 AND user_id = $2 ORDER BY ordinal";
pub(crate) const VM_SLOTS: &str = "SELECT ordinal,machine,generation,member,install FROM account_vms WHERE org_id = $1 AND user_id = $2 ORDER BY ordinal";
pub(crate) const RESERVE_MEMBER: &str =
    "INSERT INTO account_vms (org_id,user_id,ordinal,machine,generation,member,install)
    SELECT $1,$2,$3,$4,$5,$6,$7 WHERE $3::smallint=0 OR EXISTS (
        SELECT 1 FROM vm_slot_grants WHERE org_id = $1 AND user_id = $2 AND ordinal=$3
    ) ON CONFLICT DO NOTHING";

pub(crate) const RESERVE_VM: &str = "INSERT INTO account_vms (org_id,user_id,machine,generation) VALUES ($1,$2,$3,$4) ON CONFLICT DO NOTHING";
pub(crate) const RELEASE_VM: &str =
    "DELETE FROM account_vms WHERE org_id = $1 AND user_id = $2 AND generation = $3";
pub(crate) const ATTACH_RECOVERY: &str = "UPDATE account_vms SET recovery_assignment = $5 WHERE org_id = $1 AND user_id = $2 AND machine = $3 AND generation = $4 AND recovery_assignment IS NULL";
pub(crate) const READ_RECOVERY: &str = "SELECT recovery_assignment FROM account_vms WHERE org_id = $1 AND user_id = $2 AND machine = $3 AND generation = $4 AND recovery_assignment IS NOT NULL";
pub(crate) const ACCOUNT_VM: &str =
    "SELECT machine,generation FROM account_vms WHERE org_id = $1 AND user_id = $2 AND ordinal=0";
pub(crate) const AGENT_BINDINGS: &str = "SELECT b.install, b.agent, b.machine, \
    CASE WHEN c.pin IS NULL THEN b.release_sha ELSE v.digest END \
    FROM agent_bindings b LEFT JOIN fleet_channels c ON c.org_id=b.org_id \
    AND c.user_id=b.user_id AND c.pin=b.release_sha \
    LEFT JOIN fleet_versions v ON v.org_id=b.org_id AND v.user_id=b.user_id \
    AND v.machine=b.machine AND v.pin=c.pin WHERE b.org_id = $1 AND b.user_id = $2";

/// Agent enrollment is independent of GitHub and runner enrollment.
pub(crate) const AGENT_SLOTS: &str = "SELECT g.slot, g.install, b.agent, b.machine \
     FROM agent_grants g LEFT JOIN agent_bindings b USING (org_id, user_id, slot) \
     WHERE g.org_id = $1 AND g.user_id = $2 AND g.release_sha = $3 AND g.enabled ORDER BY g.slot";

pub(crate) const BIND_AGENT: &str = "INSERT INTO agent_bindings \
    (org_id, user_id, slot, install, release_sha, agent, machine) \
    SELECT org_id, user_id, slot, install, release_sha, $6, $7 FROM agent_grants \
    WHERE org_id = $1 AND user_id = $2 AND slot = $3 AND install = $4 AND release_sha = $5 \
      AND enabled ON CONFLICT DO NOTHING";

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
    ("NOTE_LIBRARIES", NOTE_LIBRARIES),
    ("INSERT_NOTE_LIBRARY", INSERT_NOTE_LIBRARY),
    ("NOTE_LIBRARY_NAMED", NOTE_LIBRARY_NAMED),
    ("NOTE_LIBRARY_SEQ", NOTE_LIBRARY_SEQ),
    ("LOCK_NOTE_LIBRARY", LOCK_NOTE_LIBRARY),
    ("MOVE_NOTE_LIBRARY", MOVE_NOTE_LIBRARY),
    ("NOTE_CHANGES", NOTE_CHANGES),
    ("NOTE_FILES_AT", NOTE_FILES_AT),
    ("PUT_NOTE_FILES", PUT_NOTE_FILES),
    ("LOCK_STORED_NOTE_OBJECTS", LOCK_STORED_NOTE_OBJECTS),
    ("STORED_NOTE_OBJECTS", STORED_NOTE_OBJECTS),
    ("TOUCH_NOTE_OBJECT", TOUCH_NOTE_OBJECT),
    ("MARK_NOTE_OBJECT_STORED", MARK_NOTE_OBJECT_STORED),
    ("NOTE_BYTES_USED", NOTE_BYTES_USED),
    ("SWEEP_NOTE_OBJECTS", SWEEP_NOTE_OBJECTS),
    ("DELETE_NOTE_OBJECTS", DELETE_NOTE_OBJECTS),
    ("UNSTORE_NOTE_OBJECTS", UNSTORE_NOTE_OBJECTS),
    ("RUNNER_SLOTS", RUNNER_SLOTS),
    ("BIND_RUNNER", BIND_RUNNER),
    ("FLEET_PINS", FLEET_PINS),
    ("FLEET_CHANNEL", FLEET_CHANNEL),
    ("FLEET_VERSIONS", FLEET_VERSIONS),
    ("RECORD_VERSION", RECORD_VERSION),
    ("RESERVE_VM", RESERVE_VM),
    ("VM_SLOTS", VM_SLOTS),
    ("VM_GRANTS", VM_GRANTS),
    ("RESERVE_MEMBER", RESERVE_MEMBER),
    ("RELEASE_VM", RELEASE_VM),
    ("ACCOUNT_VM", ACCOUNT_VM),
    ("ATTACH_RECOVERY", ATTACH_RECOVERY),
    ("READ_RECOVERY", READ_RECOVERY),
    ("AGENT_BINDINGS", AGENT_BINDINGS),
    ("AGENT_SLOTS", AGENT_SLOTS),
    ("BIND_AGENT", BIND_AGENT),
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
