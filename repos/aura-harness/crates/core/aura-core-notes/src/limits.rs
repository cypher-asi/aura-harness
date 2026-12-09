//! The limits Notes keeps, from textcat where it had one.

use std::time::Duration;

/// Most of a note put into a sidekick's prompt by one-click attach; the
/// rest is cut, with a note saying so.
pub const ATTACH_LIMIT_BYTES: usize = 64 * 1024;
/// Largest note the sidekick may edit, before or after the edit.
pub const EDIT_LIMIT_BYTES: usize = 64 * 1024;
/// Most tool rounds of one sidekick turn.
pub const MAX_TOOL_ROUNDS: u32 = 8;
/// Revisions kept per note; older ones are pruned.
pub const REVISIONS_KEPT: usize = 50;
/// Least time between two revisions taken while typing.
pub const REVISION_INTERVAL: Duration = Duration::from_secs(10 * 60);
/// How long a trashed note can be restored before it is purged.
pub const TRASH_KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Largest note the editor opens as text; bigger files open read-only.
pub const OPEN_LIMIT_BYTES: u64 = 8 * 1024 * 1024;
