//! Watching a check's log for silence: the check writes its output
//! straight into the log file, so a log whose size stays the same means
//! the check printed nothing.
//!
//! The size is read every tenth of the limit, at least every
//! [`POLL_MOST`] and at most every [`POLL_LEAST`], so a ten minute limit
//! costs one `stat` every five seconds. A log that can't be read counts
//! as unchanged: a check that never wrote one is silent too.

use std::path::Path;
use std::time::Duration;
use tokio::time::Instant;

/// The shortest wait between two reads of the log's size.
const POLL_LEAST: Duration = Duration::from_millis(10);
/// The longest wait between two reads of the log's size.
const POLL_MOST: Duration = Duration::from_secs(5);

/// Ends once `log` has stayed the same size for `silence`; never while
/// it keeps growing (or shrinking, when a new check replaced it).
pub(super) async fn watch(log: &Path, silence: Duration) {
    let every = (silence / 10).clamp(POLL_LEAST, POLL_MOST);
    let mut size = size_of(log).await;
    let mut since = Instant::now();
    loop {
        tokio::time::sleep(every).await;
        let now = size_of(log).await;
        if now != size {
            (size, since) = (now, Instant::now());
        } else if since.elapsed() >= silence {
            return;
        }
    }
}

/// `log`'s size in bytes; `None` when it can't be read.
async fn size_of(log: &Path) -> Option<u64> {
    tokio::fs::metadata(log).await.ok().map(|meta| meta.len())
}
