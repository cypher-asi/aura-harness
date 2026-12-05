//! The user changed a repo's target branch: its queue follows at once
//! instead of on its processor's next turn, and its cloud runner, when
//! it has one, is given the new target too.

use super::{known, SERVICE};
use aura_exec_merge_queue::forge::origin_key;
use aura_exec_merge_queue::RepoPaths;
use std::path::Path;

/// Have the open queue of the repo at `top` follow its target now, and
/// give its runner the target. The target it lands on; `None` when no
/// queue of the repo is open (one opened later reads the target then).
pub(crate) async fn follow_target(top: &Path) -> Option<String> {
    let service = SERVICE.get()?;
    let repo = RepoPaths::of(top).await.ok()?;
    let origin = origin_key(&repo.top).await;
    let repo_queue = known(
        &*service.queues.lock().await,
        &repo.common,
        origin.as_deref(),
    )?;
    // `None` when its processor followed it already.
    let target = match repo_queue.queue.follow_target().await {
        Some(target) => target,
        None => repo_queue.target(),
    };
    if let Some(runner) = &repo_queue.runner {
        runner.push_target(&repo.top, &target).await;
    }
    Some(target)
}
