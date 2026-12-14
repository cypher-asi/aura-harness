//! The merge queue runner a cloud node hosts for its hub
//! (`docs/merge-queue-runner.md` §3): the hub starts it once with the
//! repo's clone on this machine, then queues pushes in it and reads it.
//! The node keeps the spec it was started with and starts the runner
//! again from it when the node itself starts ([`super::queue_boot`]),
//! until a release drops it.
//!
//! The runner lands only while it holds the repo's landing lease, so the
//! hub taking over (§6) needs nothing from this node.

use super::*;
use aura_exec_merge_queue::forge::{origin_slug, Forge, GhForge};
use aura_exec_merge_queue::lease::LeaseTimes;
use aura_exec_merge_queue::runner::{
    DrainRequest, EnqueueRequest, FilesRecord, Handoff, PreshipRequest, QueueRunner, RunnerPage,
    RunnerSpec,
};
use aura_exec_merge_queue::QueueError;

/// Most finished entries one page shows.
pub(super) const MAX_FINISHED: usize = 500;
/// The file in the node's data folder its runner's spec is kept in.
const SAVED_SPEC: &str = "merge-queue-runner.json";
/// Longest one drain ask holds the runner: a hub that asked and went
/// away can't stop it for longer.
pub(super) const MAX_DRAIN_SECS: u64 = 30 * 60;

/// The runner, once started; `409` before.
pub(super) async fn runner(state: &RouterState) -> ApiResult<Arc<QueueRunner>> {
    if !state.cloud.enabled() {
        return Err(not_cloud());
    }
    state.queue.lock().await.clone().ok_or_else(|| {
        (
            StatusCode::CONFLICT,
            "no merge queue runs here; POST /v1/queue/start first".to_string(),
        )
    })
}

/// `POST /v1/queue/start`: host the runner `spec` says; the one running
/// already when it is the same.
pub(in crate::gateway) async fn queue_start_handler(
    State(state): State<RouterState>,
    Json(spec): Json<RunnerSpec>,
) -> ApiResult<impl IntoResponse> {
    if !state.cloud.enabled() {
        return Err(not_cloud());
    }
    let mut slot = state.queue.lock().await;
    if let Some(running) = slot.as_ref() {
        if running.spec() == &spec {
            // Kept again, in case the first keep failed.
            keep_spec(&state, &spec).await;
            return Ok(Json(running.page(0).await));
        }
        if running.spec().same_runner(&spec) {
            // The hub turned the checks' jail on or off: the same runner,
            // started again with its checks where the hub says.
            let started = running
                .restart_checking(spec.checks)
                .await
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
            let page = host(&mut slot, started).await;
            keep_spec(&state, &spec).await;
            return Ok(Json(page));
        }
        return Err((
            StatusCode::CONFLICT,
            format!("a runner for {} runs here", running.spec().repo.display()),
        ));
    }
    if let Some(saved) = RunnerSpec::load(&saved_spec_path(&state))
        .await
        .map_err(|e| (StatusCode::CONFLICT, e.to_string()))?
    {
        if saved.repository_id.is_some() && saved.repository_id != spec.repository_id {
            return Err((
                StatusCode::CONFLICT,
                "saved runner belongs to another repository ID".into(),
            ));
        }
    }
    let started = start_runner(spec.clone())
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let page = host(&mut slot, started).await;
    keep_spec(&state, &spec).await;
    Ok(Json(page))
}

/// Where a cloud node keeps the spec of the runner it hosts, so it starts
/// that runner again on its own when it starts ([`super::queue_boot`]):
/// in its data folder, on the machine's persistent disk.
pub(super) fn saved_spec_path(state: &RouterState) -> std::path::PathBuf {
    state.config.data_dir.join(SAVED_SPEC)
}

/// Keep `spec` for the node's next start. A start that worked stays
/// worked when this fails: the runner then needs its hub after a reboot,
/// as before, and the log says why.
async fn keep_spec(state: &RouterState, spec: &RunnerSpec) {
    let path = saved_spec_path(state);
    if let Err(error) = spec.save(&path).await {
        tracing::warn!(%error, "Could not keep the merge queue runner's spec; after a reboot it waits for its hub");
    }
}

/// Start the runner `spec` says, landing through PRs on GitHub when its
/// clone's `origin` is there. A GitHub origin needs the repository ID its
/// hub verified: every write is checked against it, so a renamed or
/// repointed origin is refused rather than written to. Without GitHub there
/// is no forge to write through and no ID to check.
pub(super) async fn start_runner(spec: RunnerSpec) -> Result<QueueRunner, QueueError> {
    let forge: Option<Arc<dyn Forge>> = match (origin_slug(&spec.repo).await, spec.repository_id) {
        (Some(slug), Some(id)) => Some(Arc::new(GhForge::new(slug).with_runner_destination(
            spec.repo.clone(),
            spec.remote.clone(),
            id,
        ))),
        (Some(_), None) => {
            return Err(QueueError::Corrupt(
                "runner needs a repository ID from its hub before it may write to GitHub".into(),
            ))
        }
        (None, Some(_)) => {
            return Err(QueueError::Corrupt(
                "runner has a repository ID but its origin is not on GitHub".into(),
            ))
        }
        (None, None) => None,
    };
    QueueRunner::start(spec, forge, LeaseTimes::default()).await
}

/// Put `started` in the node's `slot`, its intake of the remote's `aura/*`
/// branches and its scan of GitHub's open PRs going (both run only while
/// it holds the lease); its page.
pub(super) async fn host(slot: &mut Option<Arc<QueueRunner>>, started: QueueRunner) -> RunnerPage {
    let started = Arc::new(started);
    started.watch_pushes();
    if let Some(forge) = started.forge() {
        started.scan_github(forge);
    }
    let page = started.page(0).await;
    *slot = Some(started);
    page
}

/// `POST /v1/queue/restart`: replace the runner with a fresh one of the
/// same spec, as a new process would start it. A start of the same spec
/// only answers with the runner already here, so a processor stuck in a
/// run stays stuck; this one is stopped (aborted when it won't stop) and
/// the new one takes its lease back and recovers its run. When the new
/// one can't start, nothing runs here, and the hub's next start makes
/// one.
pub(in crate::gateway) async fn queue_restart_handler(
    State(state): State<RouterState>,
) -> ApiResult<impl IntoResponse> {
    if !state.cloud.enabled() {
        return Err(not_cloud());
    }
    let mut slot = state.queue.lock().await;
    let Some(running) = slot.take() else {
        return Err((
            StatusCode::CONFLICT,
            "no merge queue runs here; POST /v1/queue/start first".to_string(),
        ));
    };
    let started = running
        .restart()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(host(&mut slot, started).await))
}

/// `POST /v1/queue/entries`: queue a push, under an id of the runner's.
pub(in crate::gateway) async fn queue_enqueue_handler(
    State(state): State<RouterState>,
    Json(request): Json<EnqueueRequest>,
) -> ApiResult<impl IntoResponse> {
    let runner = runner(&state).await?;
    let answer = runner
        .enqueue(request.request)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(answer))
}

/// `POST /v1/queue/files`: record an entry's changed files.
pub(in crate::gateway) async fn queue_files_handler(
    State(state): State<RouterState>,
    Json(record): Json<FilesRecord>,
) -> ApiResult<impl IntoResponse> {
    let runner = runner(&state).await?;
    let recorded = runner
        .queue()
        .record_files(&record.id, &record.head, record.files)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(recorded))
}

#[derive(Deserialize)]
pub(in crate::gateway) struct PageQuery {
    #[serde(default)]
    pub(super) finished: usize,
}

/// `GET /v1/queue/page?finished=N`: the queue with its newest `N`
/// finished entries.
pub(in crate::gateway) async fn queue_page_handler(
    State(state): State<RouterState>,
    Query(query): Query<PageQuery>,
) -> ApiResult<impl IntoResponse> {
    let runner = runner(&state).await?;
    Ok(Json(runner.page(query.finished.min(MAX_FINISHED)).await))
}

/// `POST /v1/queue/handoff`: take in the entries the hub ran while it
/// held the lease.
pub(in crate::gateway) async fn queue_handoff_handler(
    State(state): State<RouterState>,
    Json(handoff): Json<Handoff>,
) -> ApiResult<impl IntoResponse> {
    let runner = runner(&state).await?;
    let changed = runner
        .queue()
        .import(handoff.entries)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(changed))
}

/// `POST /v1/queue/act`: a change by hand to the queue (requeue,
/// cancel, prioritize, unpark, hold, resume), on the entry the request's
/// branch and head name: the hub's ids are not the runner's.
pub(in crate::gateway) async fn queue_act_handler(
    State(state): State<RouterState>,
    Json(request): Json<aura_exec_merge_queue::runner::ActRequest>,
) -> ApiResult<impl IntoResponse> {
    use aura_exec_merge_queue::runner::RunnerApi;
    let runner = runner(&state).await?;
    let done = RunnerApi::act(runner.as_ref(), &request)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(done))
}

/// `POST /v1/queue/log`: part of a run's whole log, `404` when the
/// runner kept none of it.
pub(in crate::gateway) async fn queue_log_handler(
    State(state): State<RouterState>,
    Json(query): Json<aura_exec_merge_queue::LogQuery>,
) -> ApiResult<impl IntoResponse> {
    use aura_exec_merge_queue::runner::RunnerApi;
    let runner = runner(&state).await?;
    let chunk = RunnerApi::log(runner.as_ref(), &query)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let chunk = chunk.ok_or_else(|| (StatusCode::NOT_FOUND, "no such run log".to_string()))?;
    // The hub's node client reads that text as "no log", not a failure.
    Ok(Json(chunk))
}

/// `POST /v1/queue/drain`: finish the run under way and start no other
/// for the hold asked (renewed by each ask; zero ends it), so the hub can
/// give the runner a newer build between entries. Says whether it is
/// drained now.
pub(in crate::gateway) async fn queue_drain_handler(
    State(state): State<RouterState>,
    Json(request): Json<DrainRequest>,
) -> ApiResult<impl IntoResponse> {
    let runner = runner(&state).await?;
    let hold = std::time::Duration::from_secs(request.hold_secs.min(MAX_DRAIN_SECS));
    Ok(Json(runner.queue().drain_for(hold)))
}

/// `POST /v1/queue/preship`: check a commit an agent is about to ship,
/// pushed to its scratch ref, with the target's pre-ship command in a
/// slot of the runner's own; the job, waiting.
pub(in crate::gateway) async fn queue_preship_handler(
    State(state): State<RouterState>,
    Json(request): Json<PreshipRequest>,
) -> ApiResult<impl IntoResponse> {
    let runner = runner(&state).await?;
    Ok(Json(runner.preship_start(request)))
}

/// `GET /v1/queue/preship/{id}`: the pre-ship job `id`; `404` when this
/// runner has none of that name (the node restarted since, or it ended
/// long ago), and the hub asks again.
pub(in crate::gateway) async fn queue_preship_job_handler(
    State(state): State<RouterState>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<impl IntoResponse> {
    let runner = runner(&state).await?;
    let job = runner
        .preship_job(&id)
        .ok_or_else(|| (StatusCode::NOT_FOUND, "no such pre-ship job".to_string()))?;
    Ok(Json(job))
}

/// Longest a node's shutdown waits for its runner to stop: under the
/// 30 s systemd gives `aura-node.service` between its SIGTERM and the
/// kill, so the node ends on its own first. The runner's git work under
/// way gets 20 s of it (`processor/stop.rs`).
const SHUTDOWN_STOP: std::time::Duration = std::time::Duration::from_secs(27);

impl RouterState {
    /// Stop the runner this node hosts, if one runs: the node shuts down
    /// (SIGTERM from systemd stopping `aura-node.service`, a restart or a
    /// new build). A planned stop puts the
    /// run under way back uncharged, so the next start runs it again
    /// without counting the stop against its attempts. Gives up after
    /// [`SHUTDOWN_STOP`], and the next start then counts it as a crash.
    pub(crate) async fn stop_queue_runner(&self) {
        let stopping = async {
            let Some(runner) = self.queue.lock().await.take() else {
                return;
            };
            tracing::info!("The node shuts down; stopping its merge queue runner");
            runner.stop().await;
        };
        if tokio::time::timeout(SHUTDOWN_STOP, stopping).await.is_err() {
            tracing::warn!(
                wait_s = SHUTDOWN_STOP.as_secs(),
                "The merge queue runner didn't stop in time; the node shuts down anyway"
            );
        }
    }
}

/// `POST /v1/queue/release`: stop landing and give the lease up; the
/// runner is gone until started again, and its kept spec with it: a
/// runner that handed its queue over must not take it back at the next
/// boot.
pub(in crate::gateway) async fn queue_release_handler(
    State(state): State<RouterState>,
) -> ApiResult<impl IntoResponse> {
    release_queue(&state, false).await
}

pub(in crate::gateway) async fn queue_release_if_drained_handler(
    State(state): State<RouterState>,
) -> ApiResult<impl IntoResponse> {
    release_queue(&state, true).await
}

async fn release_queue(state: &RouterState, conditional: bool) -> ApiResult<Json<RunnerPage>> {
    if !state.cloud.enabled() {
        return Err(not_cloud());
    }
    // Serialize the entire release with start/restart. Don't acknowledge
    // a handoff if a reboot would immediately start the old owner again.
    let mut slot = state.queue.lock().await;
    let runner = slot
        .as_ref()
        .ok_or_else(|| (StatusCode::CONFLICT, "no merge queue runs here".to_string()))?;
    let reservation = if conditional {
        let guard = runner.queue().reserve_drained().ok_or_else(|| {
            (
                StatusCode::CONFLICT,
                "runner not idle and drained".to_string(),
            )
        })?;
        if runner
            .page(0)
            .await
            .entries
            .iter()
            .any(|e| e.status == aura_exec_merge_queue::MergeStatus::Running)
        {
            return Err((StatusCode::CONFLICT, "runner has a running entry".into()));
        }
        Some(guard)
    } else {
        None
    };
    RunnerSpec::forget(&saved_spec_path(state))
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
    runner
        .release()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let page = runner.page(MAX_FINISHED).await;
    drop(reservation);
    slot.take();
    Ok(Json(page))
}
