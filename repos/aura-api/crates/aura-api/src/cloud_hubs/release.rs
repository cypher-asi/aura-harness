//! Private build-cache receipts. Grants pin the executable independently
//! of storage. This namespace is never a user upload or note object.
use super::{Boxd, CloudBuildSource, VmStatus};
use crate::blob::{BlobStore, Overwrite};

pub const MAX_RECEIPT: usize = 2048;

/// Only a database pin or an independently approved publisher digest
/// can name a receipt. No caller-supplied URL or relative path.
#[must_use]
pub fn key(pin: &str) -> Option<String> {
    crate::config::is_sha256(pin).then(|| format!("fleet-releases/v1/{pin}.json"))
}

/// Require the same full source revision and build constraints as the
/// static catalog. Never include a parse error or a capability in logs.
#[must_use]
pub fn checked(bytes: &[u8], pin: &str) -> Option<CloudBuildSource> {
    if bytes.len() > MAX_RECEIPT {
        return None;
    }
    let source: CloudBuildSource = serde_json::from_slice(bytes).ok()?;
    source.check().ok()?;
    (source.sha256 == pin && matches!(source.commit.len(), 40 | 64)).then_some(source)
}

/// Stage an already reviewed publisher receipt without granting access.
/// This is an operator operation, never exposed as a device route.
///
/// # Errors
/// Reject unknown holders, mismatched pins and replacement attempts.
pub async fn stage(
    store: &BlobStore,
    boxd: &dyn Boxd,
    bytes: &[u8],
    commit: &str,
    pin: &str,
) -> Result<(), &'static str> {
    let path = key(pin).ok_or("invalid digest")?;
    let source = checked(bytes, pin)
        .filter(|source| source.commit == commit)
        .ok_or("invalid or mismatched receipt")?;
    boxd.get(&source.holder)
        .await
        .ok()
        .flatten()
        .filter(|vm| {
            vm.name == source.holder
                && vm.domain == format!("{}.boxd.sh", source.holder)
                && vm.is_build_holder()
                && vm.status == VmStatus::Running
        })
        .ok_or("private build holder unavailable")?;
    // Persist only the allowlisted fields, never raw publisher output.
    let receipt = serde_json::to_vec(&source).map_err(|_| "invalid receipt")?;
    store
        .put(&path, receipt, Overwrite::Never)
        .await
        .map_err(|_| "receipt not stored; check for an existing registration")
}
