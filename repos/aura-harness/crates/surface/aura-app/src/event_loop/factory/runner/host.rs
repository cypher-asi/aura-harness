//! The runners as the HOST tab sees them (a row each), their programmed
//! instances' Stop, and `/cloud stop-runner`, which gives every repo's
//! queue back to the hub.

use super::{lock, RunnerHook};
use crate::event_loop::programmed::{self, RunnerUpdate};
use aura_engine_cloud::hub::CloudHub;
use aura_exec_merge_queue::runner::RunnerLink;
use aura_exec_merge_queue::RepoPaths;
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

/// The HOST tab's runner rows, each named by its programmed instance's
/// code.
pub(crate) fn rows() -> Vec<aura_ui::host::RunnerRow> {
    live_hooks()
        .iter()
        .map(|hook| aura_ui::host::RunnerRow {
            code: programmed::code_of(&hook.key).unwrap_or_default(),
            ..lock(&hook.status).row()
        })
        .collect()
}

/// The key a repo's runner is kept by: its common dir.
pub(super) fn repo_key(repo: &RepoPaths) -> String {
    repo.common.display().to_string()
}

/// What `repo`'s queue publishes of its merge runner: with its cloud
/// runner's `hook`, what that saw.
pub(in crate::event_loop::factory) fn update_of(
    repo: &RepoPaths,
    hook: Option<&RunnerHook>,
) -> RunnerUpdate {
    RunnerUpdate {
        key: repo_key(repo),
        label: super::repo_name(repo),
        facts: hook.map(|hook| {
            let mut facts = lock(&hook.status).facts();
            facts.stoppable &= !hook.follower;
            facts
        }),
    }
}

/// Stop the cloud runner of the repo kept by `key` (its instance's Stop
/// in AGENTS); what to tell the user, or `None` when it has none.
pub(crate) async fn stop_repo(key: &str) -> Option<String> {
    if let Some(why) = crate::event_loop::factory::service::refuse_local_landing() {
        return Some(why.to_string());
    }
    let hook = live_hooks().into_iter().find(|hook| hook.key == key)?;
    Some(hook.stop().await)
}

/// Stop every runner (`/cloud stop-runner`); what to tell the user.
pub(crate) async fn stop_all() -> String {
    if let Some(why) = crate::event_loop::factory::service::refuse_local_landing() {
        return why.to_string();
    }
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
