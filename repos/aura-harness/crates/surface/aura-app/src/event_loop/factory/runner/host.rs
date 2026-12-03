//! The runners as the HOST tab sees them: a row each, and its Stop button
//! (`/cloud stop-runner`), which gives every repo's queue back to the hub.

use super::{lock, RunnerHook};
use aura_engine_cloud::hub::CloudHub;
use aura_exec_merge_queue::runner::RunnerLink;
use std::sync::{Arc, Weak};

/// Every repo's runner hook.
static HOOKS: std::sync::Mutex<Vec<Weak<RunnerHook>>> = std::sync::Mutex::new(Vec::new());

/// Keep `hook` for the HOST tab, for as long as its queue keeps it.
pub(super) fn register(hook: &Arc<RunnerHook>) {
    lock(&HOOKS).push(Arc::downgrade(hook));
}

pub(super) fn live_hooks() -> Vec<Arc<RunnerHook>> {
    let mut hooks = lock(&HOOKS);
    hooks.retain(|hook| hook.strong_count() > 0);
    hooks.iter().filter_map(Weak::upgrade).collect()
}

/// The HOST tab's runner rows.
pub(crate) fn rows() -> Vec<aura_ui::host::RunnerRow> {
    live_hooks()
        .iter()
        .map(|hook| lock(&hook.status).row())
        .collect()
}

/// Whether a runner may be stopped now (the HOST tab's Stop button): one
/// the app stopped may be, so it isn't tried again.
pub(crate) fn stoppable() -> bool {
    live_hooks().iter().any(|hook| {
        let shown = lock(&hook.status);
        !shown.is_stopped() || shown.stopped_by_app()
    })
}

/// Stop every runner (the Stop button); what to tell the user.
pub(crate) async fn stop_all() -> String {
    let hooks = live_hooks();
    if hooks.is_empty() {
        return "No merge queue runner runs; merges land on this computer.".to_string();
    }
    let mut said = Vec::new();
    for hook in hooks {
        said.push(hook.stop().await);
    }
    said.join(" ")
}

/// Stop `link`'s runner on `machine`: hand the queue and the lease back to
/// the hub and hibernate the machine. Says how it went.
pub(super) async fn stop_runner(cloud: &CloudHub, link: &RunnerLink, machine: &str) -> String {
    let provider = cloud.fleet().provider();
    let stopped =
        aura_engine_cloud::queue_runner::status::stop(provider.as_ref(), link, machine).await;
    match stopped {
        Ok(stopped) => match stopped.handback {
            None => format!(
                "Stopped the merge queue runner {machine}: merges land on this computer, and the machine hibernates."
            ),
            Some(why) => {
                format!("Stopped the merge queue runner {machine} ({why}); it hibernates.")
            }
        },
        Err(error) => format!(
            "The hub took the merge queue back, but {machine} could not be hibernated: {error}"
        ),
    }
}
