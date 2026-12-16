//! The transfer tools: `upload_scene` and `download_outputs` check their
//! arguments, ask Render where the bytes go or come from, start the
//! transfer in the background and return its id; `transfer_status`
//! shows where the caller's transfers are.

use super::args;
use super::{RenderOp, RenderSession};
use crate::render_network::api::Renderer;
use crate::render_network::transfer::{
    check_room, inspect, is_there, renders_dir, run_download, run_upload, upload_path,
    DownloadPlan, OutputFile, TransferHandle, TransferKind, TransferLimits, Transfers, UploadPlan,
    UploadRequest, RENDERS_DIR,
};
use crate::render_network::RenderError;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long finishing an upload may take once its bytes are sent.
const FINISH_TIMEOUT: Duration = Duration::from_secs(60);

/// Longest scene name sent to Render.
const MAX_SCENE_NAME: usize = 200;

/// The caller's workspace, which transfers need.
fn workspace(session: &RenderSession, tool: &str) -> Result<PathBuf, RenderError> {
    session.workspace.clone().ok_or_else(|| {
        RenderError::invalid(
            tool,
            "this caller has no workspace, so nothing can be uploaded from or downloaded into it",
        )
    })
}

/// Run blocking `work` (file checks) off the async threads.
pub(crate) async fn blocking<T: Send + 'static>(
    tool: &str,
    work: impl FnOnce() -> Result<T, RenderError> + Send + 'static,
) -> Result<T, RenderError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| RenderError::invalid(tool, format!("the file check stopped: {error}")))?
}

/// What `upload_scene` sends: the file and Render's request for it.
pub(crate) struct CheckedUpload {
    pub(crate) file: PathBuf,
    pub(crate) request: UploadRequest,
}

/// Check the archive `args` name, in `workspace`.
pub(crate) async fn check_upload(
    limits: TransferLimits,
    tool: &str,
    args: &Value,
    workspace: PathBuf,
) -> Result<CheckedUpload, RenderError> {
    let path = args::string(tool, args, "path")?;
    let renderer = args::renderer(tool, args)?;
    let name = args::optional_string(tool, args, "name")?;
    let owned_tool = tool.to_string();
    let (file, archive) = blocking(tool, move || {
        let file = upload_path(&owned_tool, &workspace, &path)?;
        let archive = inspect(&file, renderer, &limits)
            .map_err(|why| RenderError::invalid(&owned_tool, format!("{path}: {why}")))?;
        Ok((file, archive))
    })
    .await?;
    let name = name.unwrap_or_else(|| file_name(&file));
    if name.len() > MAX_SCENE_NAME || name.chars().any(char::is_control) {
        return Err(RenderError::invalid(
            tool,
            "`name` must be at most 200 characters, with no control characters",
        ));
    }
    Ok(CheckedUpload {
        file,
        request: UploadRequest {
            name,
            size: archive.size,
            renderer: archive.renderer,
            kind: archive.kind,
        },
    })
}

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(crate) const fn renderer_name(renderer: Renderer) -> &'static str {
    match renderer {
        Renderer::Cycles => "cycles",
        Renderer::Octane => "octane",
        Renderer::Redshift => "redshift",
    }
}

/// Render's plan for `request`, checked.
pub(super) async fn plan_upload(
    session: &RenderSession,
    request: &UploadRequest,
) -> Result<UploadPlan, RenderError> {
    let plan = session.api.start_upload(&session.token, request).await?;
    plan.check(request.size)?;
    Ok(plan)
}

pub(super) async fn upload_scene(
    session: &RenderSession,
    args: &Value,
) -> Result<Value, RenderError> {
    let tool = RenderSession::tool(RenderOp::UploadScene);
    let workspace = workspace(session, &tool)?;
    let checked = check_upload(session.transfer_limits, &tool, args, workspace).await?;
    let request = checked.request;
    let handle = session
        .transfers
        .begin(
            &session.agent,
            TransferKind::Upload,
            &request.name,
            (Some(request.size), None),
        )
        .map_err(|why| RenderError::transfer_limit(&tool, why))?;
    let plan = match plan_upload(session, &request).await {
        Ok(plan) => plan,
        Err(error) => {
            handle.abandon();
            return Err(error);
        }
    };
    let id = handle.id().to_string();
    let parts = plan.parts.len();
    tokio::spawn(upload_task(session.clone(), handle, checked.file, plan));
    Ok(json!({
        "transfer_id": id,
        "scene_name": request.name,
        "bytes": request.size,
        "renderer": renderer_name(request.renderer),
        "parts": parts,
        "next": "follow it with render_network_transfer_status; once done the scene is in \
                 render_network_list_scenes, and you are told in your inbox",
    }))
}

/// Send the bytes, then finish the upload with Render.
async fn upload_task(
    session: RenderSession,
    handle: TransferHandle,
    file: PathBuf,
    plan: UploadPlan,
) {
    let transfers = &session.transfers;
    let sent = run_upload(
        transfers.mover(),
        &file,
        &plan,
        transfers.times(),
        handle.progress(),
    )
    .await;
    let receipts = match sent {
        Ok(receipts) => receipts,
        Err(error) => return handle.fail(format!("upload of {}: {error}", file_name(&file))),
    };
    let finish = session
        .api
        .finish_upload(&session.token, &plan.upload_id, &receipts);
    match tokio::time::timeout(FINISH_TIMEOUT, finish).await {
        Ok(Ok(scene)) => {
            let summary = format!(
                "uploaded {} as scene {} ({}){}",
                file_name(&file),
                scene.id,
                scene.name,
                if scene.ready {
                    ""
                } else {
                    "; Render is still processing it"
                }
            );
            handle.finish(summary, json!({ "scene": scene }));
        }
        Ok(Err(error)) => handle.fail(format!(
            "the bytes of {} were sent but finishing the upload failed: {error}",
            file_name(&file)
        )),
        Err(_) => handle.fail(format!(
            "the bytes of {} were sent but Render didn't finish the upload within {}s; check \
             render_network_list_scenes before uploading again",
            file_name(&file),
            FINISH_TIMEOUT.as_secs()
        )),
    }
}

/// Job `job_id`'s approved files, checked, and how many wait for
/// approval.
pub(super) async fn plan_download(
    session: &RenderSession,
    tool: &str,
    job_id: &str,
) -> Result<(DownloadPlan, usize), RenderError> {
    let files = session.api.job_outputs(&session.token, job_id).await?;
    let all = DownloadPlan {
        job_id: job_id.to_string(),
        files,
    };
    all.check()?;
    let total = all.files.len();
    let approved: Vec<OutputFile> = all.files.into_iter().filter(|f| f.approved).collect();
    let waiting = total - approved.len();
    if approved.is_empty() {
        let why = if total == 0 {
            format!(
                "job {job_id} has no rendered frames yet; follow it with render_network_job_status"
            )
        } else {
            format!(
                "job {job_id} has no approved frames yet; {waiting} wait for approval \
                 (render_network_approve_frames)"
            )
        };
        return Err(RenderError::invalid(tool, why));
    }
    Ok((
        DownloadPlan {
            job_id: job_id.to_string(),
            files: approved,
        },
        waiting,
    ))
}

/// The files of `plan` not yet in `dir`, and the bytes they hold when
/// every size is known.
pub(crate) async fn still_missing(dir: &Path, plan: &DownloadPlan) -> (usize, Option<u64>) {
    let mut missing = 0usize;
    let mut bytes = Some(0u64);
    for file in &plan.files {
        if is_there(&dir.join(&file.name), file.size).await {
            continue;
        }
        missing += 1;
        bytes = bytes
            .zip(file.size)
            .map(|(sum, size)| sum.saturating_add(size));
    }
    (missing, bytes)
}

/// Whether `bytes` fit the download limit and the disk under `dir`.
pub(crate) async fn check_download_room(
    (transfers, limit): (&Transfers, u64),
    tool: &str,
    dir: &Path,
    bytes: Option<u64>,
) -> Result<(), RenderError> {
    let Some(bytes) = bytes else { return Ok(()) };
    if bytes > limit {
        return Err(RenderError::transfer_limit(
            tool,
            format!("the frames are {bytes} bytes and downloads are limited to {limit} (max_download_gb)"),
        ));
    }
    let disk = transfers.disk();
    let owned = dir.to_path_buf();
    let free = tokio::task::spawn_blocking(move || disk.available(&owned))
        .await
        .ok()
        .flatten();
    check_room(free, bytes).map_err(|why| RenderError::transfer_limit(tool, why))
}

pub(super) async fn download_outputs(
    session: &RenderSession,
    args: &Value,
) -> Result<Value, RenderError> {
    let tool = RenderSession::tool(RenderOp::DownloadOutputs);
    let workspace = workspace(session, &tool)?;
    let job_id = args::id(&tool, args, "job_id")?;
    let (plan, waiting) = plan_download(session, &tool, &job_id).await?;
    let (owned_tool, owned_job) = (tool.clone(), job_id.clone());
    let dir = blocking(&tool, move || {
        renders_dir(&owned_tool, &workspace, &owned_job)
    })
    .await?;
    let (missing, bytes) = still_missing(&dir, &plan).await;
    let to = format!("{RENDERS_DIR}/{job_id}/");
    if missing == 0 {
        return Ok(json!({
            "transfer_id": null, "job_id": job_id, "to": to,
            "already_there": plan.files.len(), "waiting_for_approval": waiting,
        }));
    }
    let limit = session.transfer_limits.max_download_bytes;
    check_download_room((&session.transfers, limit), &tool, &dir, bytes).await?;
    let parts = u32::try_from(plan.files.len()).ok();
    let handle = session
        .transfers
        .begin(
            &session.agent,
            TransferKind::Download,
            &format!("job {job_id}"),
            (bytes, parts),
        )
        .map_err(|why| RenderError::transfer_limit(&tool, why))?;
    let id = handle.id().to_string();
    let already_there = plan.files.len() - missing;
    tokio::spawn(download_task(session.clone(), handle, dir, plan));
    Ok(json!({
        "transfer_id": id,
        "job_id": job_id,
        "to": to,
        "files": missing,
        "already_there": already_there,
        "bytes": bytes,
        "waiting_for_approval": waiting,
        "next": "follow it with render_network_transfer_status; you are told in your inbox when \
                 it ends",
    }))
}

async fn download_task(
    session: RenderSession,
    handle: TransferHandle,
    dir: PathBuf,
    plan: DownloadPlan,
) {
    let transfers = &session.transfers;
    let fetched = run_download(
        transfers.mover(),
        &dir,
        &plan.files,
        session.transfer_limits.max_download_bytes,
        transfers.times(),
        handle.progress(),
    )
    .await;
    let to = format!("{RENDERS_DIR}/{}/", plan.job_id);
    match fetched {
        Ok(summary) => handle.finish(
            format!(
                "downloaded {} frames of job {} into {to} ({} already there)",
                summary.downloaded, plan.job_id, summary.skipped
            ),
            json!({ "to": to, "download": summary }),
        ),
        Err(error) => handle.fail(format!(
            "download of job {} into {to}: {error}. Frames already written stay; run it again \
             to fetch the rest",
            plan.job_id
        )),
    }
}

pub(super) fn status(session: &RenderSession, args: &Value) -> Result<Value, RenderError> {
    status_of(&session.transfers, &session.agent, args)
}

/// `agent`'s transfers in `table`, or the one `args` names.
pub(crate) fn status_of(
    table: &Transfers,
    agent: &str,
    args: &Value,
) -> Result<Value, RenderError> {
    let tool = RenderSession::tool(RenderOp::TransferStatus);
    let wanted = args::optional_string(&tool, args, "transfer_id")?;
    let mut transfers = table.of_agent(agent);
    if let Some(id) = &wanted {
        transfers.retain(|view| &view.id == id);
        if transfers.is_empty() {
            return Err(RenderError::NotFound {
                call: "transfer status",
                what: format!("transfer {id} of this agent"),
            });
        }
    }
    Ok(json!({
        "transfers": transfers,
        "note": "transfers are kept in memory: a restart of the app forgets them; a download \
                 run again skips frames already there",
    }))
}
