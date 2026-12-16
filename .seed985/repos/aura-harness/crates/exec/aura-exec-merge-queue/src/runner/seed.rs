//! A starting runner's entry ids, moved past every id the target's
//! history names (`docs/merge-queue-roadmap.md` §2.2): a runner on a
//! fresh disk counted from q1, and gave ids main already had (q1 to q18
//! between q781 and q874, hub q851 landed as runner q56).

use crate::error::QueueError;
use crate::git;
use crate::processor::MergeQueue;
use crate::state::highest_landed_id;
use std::path::Path;
use std::time::Duration;

/// Where the target is fetched to for its history.
const SEED_REF: &str = "refs/aura-queue/seed";
/// Longest the seed may take, well inside the start's limit
/// ([`super::START_LIMIT`]).
const SEED_LIMIT: Duration = Duration::from_secs(20);

/// Move `queue`'s next id past every id the history of `target` on
/// `remote` names, as the repo at `top` fetches it. A seed that fails is
/// logged and the start goes on: the queue file's own counter still
/// holds, and every id this runner gave is past it.
pub(super) async fn seed_ids(queue: &MergeQueue, top: &Path, remote: &str, target: &str) {
    let found = tokio::time::timeout(SEED_LIMIT, landed_ids(top, remote, target)).await;
    let landed = match found {
        Ok(Ok(Some(landed))) => landed,
        Ok(Ok(None)) => return,
        Ok(Err(error)) => {
            tracing::warn!(%error, %target, "Could not read the target's entry ids; the queue's own count goes on");
            return;
        }
        Err(_) => {
            tracing::warn!(%target, "Reading the target's entry ids timed out; the queue's own count goes on");
            return;
        }
    };
    match queue.seed_ids(landed).await {
        Ok(true) => tracing::info!(landed, "Merge queue ids start past the target's last"),
        Ok(false) => {}
        Err(error) => tracing::warn!(%error, "Could not save the merge queue's next id"),
    }
}

/// The highest entry id `target`'s first-parent history names, after one
/// fetch of it.
async fn landed_ids(top: &Path, remote: &str, target: &str) -> Result<Option<u64>, QueueError> {
    let spec = format!("+refs/heads/{target}:{SEED_REF}");
    let fetch = [
        &git::FETCH_ARGS[..],
        &["--no-write-fetch-head", remote, &spec],
    ]
    .concat();
    git::ok(top, &fetch, SEED_LIMIT).await?;
    let log = git::ok(
        top,
        &["log", "--first-parent", "--format=%B", SEED_REF, "--"],
        SEED_LIMIT,
    )
    .await?;
    Ok(highest_landed_id(&log))
}
