//! [`Notes`]: each signed-in user's synced Notes, as the desktop app's
//! Notes sync reads and writes them (README, "Notes").
//!
//! # Storage
//!
//! - **Records** in aura-db's notes tables (`0005_notes.sql`): a library
//!   per synced folder, a row per path (its version, hash, size and the
//!   library's commit number that last wrote it, a deletion kept as a
//!   tombstone), and a row per content hash the user holds.
//! - **Contents** in the private Vercel Blob store the uploads use, at
//!   [`object_key`]: `notes/<owner>/<sha256>`, the owner derived from the
//!   signed-in user as for uploads, so one user can never name another's
//!   object. Empty contents never go to Blob.
//!
//! # Invariants
//!
//! - Every call is scoped to the caller's tenant, org and user, and the
//!   tables' policies bind both: one user never reads or changes
//!   another's notes.
//! - An object row is touched before its bytes go to Blob and marked
//!   stored after; a file may name only a stored object.
//! - [`Notes::sweep`] removes only objects no file names that weren't
//!   touched for [`SWEEP_GRACE`], and removes their bytes from Blob
//!   before their rows, while holding them locked, so a concurrent upload
//!   or commit never loses an object. When the removal fails, the rows are
//!   marked not stored, so no commit names bytes that may be gone.

mod memory;
mod names;

pub use memory::MemoryNotes;
pub use names::{LibraryName, NotePath, Sha256, EMPTY_SHA256};

use crate::auth::ZosUserId;
use crate::blob::BlobError;
use crate::error::ApiError;
use async_trait::async_trait;
use aura_db::{
    DbError, NoteChange, NoteCommit, NoteLibrary, NotePage, PgPool, Tenant, TenantTx, Uuid,
};
use std::time::Duration;

/// The most entries a commit, or hashes a lookup, may carry.
pub const MAX_ITEMS: usize = 200;
/// The most files one page of a changes feed holds.
pub const PAGE_MAX: usize = 1000;
/// The bytes of contents one user may keep: 512 MiB.
pub const QUOTA_BYTES: u64 = 512 * 1024 * 1024;
/// How long an object no file names is kept after it was last touched.
pub const SWEEP_GRACE: Duration = Duration::from_secs(3600);
/// The most objects one sweep removes.
pub const SWEEP_LIMIT: usize = 100;

/// The Blob pathname of `user`'s contents `sha256`.
#[must_use]
pub fn object_key(user: &ZosUserId, sha256: &str) -> String {
    format!("notes/{}/{sha256}", crate::uploads::owner(user))
}

/// Removes contents from where their bytes are kept, for a sweep.
#[async_trait]
pub trait Remover: Send + Sync {
    /// Remove the contents `hashes`.
    async fn remove(&self, hashes: &[String]) -> Result<(), BlobError>;
}

/// The notes of a signed-in caller's tenant.
#[async_trait]
pub trait Notes: Send + Sync {
    /// Every library, by name.
    async fn libraries(&self, tenant: Tenant) -> Result<Vec<NoteLibrary>, DbError>;

    /// The library called `name`, made when there is none, and whether it
    /// was made.
    async fn ensure_library(
        &self,
        tenant: Tenant,
        name: &LibraryName,
    ) -> Result<(NoteLibrary, bool), DbError>;

    /// Up to `limit` files of `library` written after commit `since`,
    /// oldest first; `None` when the library isn't the tenant's.
    async fn changes(
        &self,
        tenant: Tenant,
        library: Uuid,
        since: i64,
        limit: usize,
    ) -> Result<Option<NotePage>, DbError>;

    /// Commit `changes` to `library`, all or nothing; `None` when the
    /// library isn't the tenant's.
    async fn commit(
        &self,
        tenant: Tenant,
        library: Uuid,
        changes: &[NoteChange],
    ) -> Result<Option<Vec<NoteCommit>>, DbError>;

    /// Which of `hashes` are stored.
    async fn stored(&self, tenant: Tenant, hashes: &[String]) -> Result<Vec<String>, DbError>;

    /// Make the object `sha256` of `size` bytes or move its touch to now;
    /// whether it is stored already.
    async fn touch(&self, tenant: Tenant, sha256: &Sha256, size: u64) -> Result<bool, DbError>;

    /// Mark the object `sha256` stored.
    async fn mark_stored(&self, tenant: Tenant, sha256: &Sha256) -> Result<(), DbError>;

    /// The bytes of the tenant's stored objects.
    async fn bytes_used(&self, tenant: Tenant) -> Result<u64, DbError>;

    /// Remove up to [`SWEEP_LIMIT`] objects no file names that weren't
    /// touched for `grace`, their bytes through `remover` first; how many.
    async fn sweep(
        &self,
        tenant: Tenant,
        grace: Duration,
        remover: &dyn Remover,
    ) -> Result<usize, ApiError>;
}

/// [`Notes`] in Postgres, through aura-db.
pub struct PgNotes {
    pool: PgPool,
}

impl PgNotes {
    /// Serve from `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn begin(&self, tenant: Tenant) -> Result<TenantTx, DbError> {
        TenantTx::begin(&self.pool, tenant).await
    }
}

/// `n` as the database's count, saturating.
fn signed(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

#[async_trait]
impl Notes for PgNotes {
    async fn libraries(&self, tenant: Tenant) -> Result<Vec<NoteLibrary>, DbError> {
        let mut tx = self.begin(tenant).await?;
        aura_db::note_libraries(&mut tx).await
    }

    async fn ensure_library(
        &self,
        tenant: Tenant,
        name: &LibraryName,
    ) -> Result<(NoteLibrary, bool), DbError> {
        let mut tx = self.begin(tenant).await?;
        let found = aura_db::ensure_note_library(&mut tx, name.as_str()).await?;
        tx.commit().await?;
        Ok(found)
    }

    async fn changes(
        &self,
        tenant: Tenant,
        library: Uuid,
        since: i64,
        limit: usize,
    ) -> Result<Option<NotePage>, DbError> {
        let mut tx = self.begin(tenant).await?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        aura_db::note_changes(&mut tx, library, since, limit).await
    }

    async fn commit(
        &self,
        tenant: Tenant,
        library: Uuid,
        changes: &[NoteChange],
    ) -> Result<Option<Vec<NoteCommit>>, DbError> {
        let mut tx = self.begin(tenant).await?;
        let results = aura_db::commit_notes(&mut tx, library, changes).await?;
        if results.is_some() {
            tx.commit().await?;
        }
        Ok(results)
    }

    async fn stored(&self, tenant: Tenant, hashes: &[String]) -> Result<Vec<String>, DbError> {
        let mut tx = self.begin(tenant).await?;
        let held = aura_db::stored_note_objects(&mut tx, hashes).await?;
        Ok(held.into_iter().map(|(hash, _)| hash).collect())
    }

    async fn touch(&self, tenant: Tenant, sha256: &Sha256, size: u64) -> Result<bool, DbError> {
        let mut tx = self.begin(tenant).await?;
        let stored = aura_db::touch_note_object(&mut tx, sha256.as_str(), signed(size)).await?;
        tx.commit().await?;
        Ok(stored)
    }

    async fn mark_stored(&self, tenant: Tenant, sha256: &Sha256) -> Result<(), DbError> {
        let mut tx = self.begin(tenant).await?;
        aura_db::mark_note_object_stored(&mut tx, sha256.as_str()).await?;
        tx.commit().await
    }

    async fn bytes_used(&self, tenant: Tenant) -> Result<u64, DbError> {
        let mut tx = self.begin(tenant).await?;
        let used = aura_db::note_bytes_used(&mut tx).await?;
        Ok(u64::try_from(used).unwrap_or(0))
    }

    async fn sweep(
        &self,
        tenant: Tenant,
        grace: Duration,
        remover: &dyn Remover,
    ) -> Result<usize, ApiError> {
        let mut tx = self.begin(tenant).await?;
        let limit = i64::try_from(SWEEP_LIMIT).unwrap_or(i64::MAX);
        let unused = aura_db::sweep_note_objects(&mut tx, grace, limit).await?;
        if unused.is_empty() {
            return Ok(0);
        }
        // Bytes first, rows after, all while the rows stay locked. A
        // removal that fails may have taken some bytes: those rows are
        // marked not stored, so they read as missing and are sent again,
        // and the next sweep tries the removal again.
        if let Err(error) = remover.remove(&unused).await {
            aura_db::unstore_note_objects(&mut tx, &unused).await?;
            tx.commit().await?;
            return Err(error.into());
        }
        aura_db::delete_note_objects(&mut tx, &unused).await?;
        tx.commit().await?;
        Ok(unused.len())
    }
}
