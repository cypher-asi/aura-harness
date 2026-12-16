//! A cloud machine's half of a transfer (phase R4): the machine checks
//! the archive or the disk in its own workspace and moves the bytes
//! with the presigned URLs the hub asks Render for. Each step that needs
//! the token goes to the hub through a [`HubLink`] (the node's
//! integration call); no token reaches the machine.
//!
//! The machine keeps its own [`Transfers`]: `transfer_status` reads it,
//! and a transfer's end shows only there (no inbox line yet).

use super::tools::node_steps::NODE_KEY;
use super::tools::transfer::{
    blocking, check_download_room, check_upload, file_name, renderer_name, status_of, still_missing,
};
use super::transfer::{
    renders_dir, run_download, run_upload, DownloadPlan, OutputFile, PartReceipt, TransferHandle,
    TransferKind, TransferLimits, Transfers, UploadPlan, RENDERS_DIR, RENDER_MAX_UPLOAD_BYTES,
};
use super::{RenderError, Scene};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

/// Most pages of a download plan asked for: 10,000 files.
const MAX_PAGES: usize = 50;

/// The hub, as one transfer tool on a machine reaches it.
#[async_trait]
pub trait HubLink: Send + Sync {
    /// Run the tool on the hub with `args`: its answer, or why it failed.
    async fn ask(&self, args: Value) -> Result<Value, String>;
}

/// One transfer call on a machine.
#[derive(Clone)]
pub struct NodeCall {
    /// The hub, for this tool
    pub link: Arc<dyn HubLink>,
    /// The machine's transfers
    pub transfers: Arc<Transfers>,
    /// The machine's agent (hex id)
    pub agent: String,
    /// Its workspace
    pub workspace: PathBuf,
}

fn from_hub<T: serde::de::DeserializeOwned>(answer: &Value, key: &str) -> Result<T, String> {
    serde_json::from_value(answer[key].clone())
        .map_err(|e| format!("the app answered a transfer step without a usable `{key}`: {e}"))
}

/// `render_network_upload_scene` on a machine.
///
/// # Errors
/// The archive's check, the hub's refusal, or a plan that doesn't fit.
pub async fn upload(call: NodeCall, args: &Value) -> Result<Value, String> {
    let tool = "render_network_upload_scene";
    // The hub holds `max_upload_gb`; here only Render's own limit.
    let limits = TransferLimits {
        max_upload_bytes: RENDER_MAX_UPLOAD_BYTES,
        max_download_bytes: 0,
    };
    let checked = check_upload(limits, tool, args, call.workspace.clone())
        .await
        .map_err(|e| e.to_string())?;
    let request = checked.request;
    let handle = call
        .transfers
        .begin(
            &call.agent,
            TransferKind::Upload,
            &request.name,
            (Some(request.size), None),
        )
        .map_err(|why| RenderError::transfer_limit(tool, why).to_string())?;
    let asked = call
        .link
        .ask(json!({ NODE_KEY: {"step": "plan", "request": request} }))
        .await;
    let plan = asked
        .and_then(|answer| from_hub::<UploadPlan>(&answer, "plan"))
        .and_then(|plan| {
            plan.check(request.size)
                .map(|()| plan)
                .map_err(|e| e.to_string())
        });
    let plan = match plan {
        Ok(plan) => plan,
        Err(why) => {
            handle.abandon();
            return Err(why);
        }
    };
    let id = handle.id().to_string();
    let parts = plan.parts.len();
    tokio::spawn(upload_task(call, handle, checked.file, plan));
    Ok(json!({
        "transfer_id": id,
        "scene_name": request.name,
        "bytes": request.size,
        "renderer": renderer_name(request.renderer),
        "parts": parts,
        "next": "poll render_network_transfer_status until it is done (no message comes on a \
                 cloud machine); the scene then shows in render_network_list_scenes",
    }))
}

async fn upload_task(call: NodeCall, handle: TransferHandle, file: PathBuf, plan: UploadPlan) {
    let transfers = &call.transfers;
    let sent = run_upload(
        transfers.mover(),
        &file,
        &plan,
        transfers.times(),
        handle.progress(),
    )
    .await;
    let parts: Vec<PartReceipt> = match sent {
        Ok(parts) => parts,
        Err(error) => return handle.fail(format!("upload of {}: {error}", file_name(&file))),
    };
    let finish =
        json!({ NODE_KEY: {"step": "finish", "upload_id": plan.upload_id, "parts": parts} });
    let scene = call
        .link
        .ask(finish)
        .await
        .and_then(|answer| from_hub::<Scene>(&answer, "scene"));
    match scene {
        Ok(scene) => handle.finish(
            format!(
                "uploaded {} as scene {} ({})",
                file_name(&file),
                scene.id,
                scene.name
            ),
            json!({ "scene": scene }),
        ),
        Err(why) => handle.fail(format!(
            "the bytes of {} were sent but finishing the upload failed: {why}",
            file_name(&file)
        )),
    }
}

/// The job's approved files, page by page, how many wait for approval,
/// and the hub's download limit.
async fn download_plan(
    link: &dyn HubLink,
    job_id: &str,
) -> Result<(DownloadPlan, u64, u64), String> {
    let mut files: Vec<OutputFile> = Vec::new();
    let (mut waiting, mut limit) = (0u64, 0u64);
    for _ in 0..MAX_PAGES {
        let step = json!({"job_id": job_id, NODE_KEY: {"step": "plan", "offset": files.len()}});
        let answer = link.ask(step).await?;
        let page: Vec<OutputFile> = from_hub(&answer, "files")?;
        let total: usize = from_hub(&answer, "total")?;
        waiting = from_hub(&answer, "waiting_for_approval")?;
        limit = from_hub(&answer, "max_download_bytes")?;
        let empty = page.is_empty();
        files.extend(page);
        if empty || files.len() >= total {
            break;
        }
    }
    let plan = DownloadPlan {
        job_id: job_id.to_string(),
        files,
    };
    plan.check().map_err(|e| e.to_string())?;
    Ok((plan, waiting, limit))
}

/// `render_network_download_outputs` on a machine.
///
/// # Errors
/// A bad job id, the hub's refusal, the download limit or the disk.
pub async fn download(call: NodeCall, args: &Value) -> Result<Value, String> {
    let tool = "render_network_download_outputs";
    let job_id = super::tools::args::id(tool, args, "job_id").map_err(|e| e.to_string())?;
    let (plan, waiting, limit) = download_plan(call.link.as_ref(), &job_id).await?;
    let (workspace, owned_job) = (call.workspace.clone(), job_id.clone());
    let dir = blocking(tool, move || renders_dir(tool, &workspace, &owned_job))
        .await
        .map_err(|e| e.to_string())?;
    let (missing, bytes) = still_missing(&dir, &plan).await;
    let to = format!("{RENDERS_DIR}/{job_id}/");
    if missing == 0 {
        return Ok(json!({"transfer_id": null, "job_id": job_id, "to": to,
                         "already_there": plan.files.len(), "waiting_for_approval": waiting}));
    }
    check_download_room((&call.transfers, limit), tool, &dir, bytes)
        .await
        .map_err(|e| e.to_string())?;
    let parts = u32::try_from(plan.files.len()).ok();
    let handle = call
        .transfers
        .begin(
            &call.agent,
            TransferKind::Download,
            &format!("job {job_id}"),
            (bytes, parts),
        )
        .map_err(|why| RenderError::transfer_limit(tool, why).to_string())?;
    let id = handle.id().to_string();
    let already_there = plan.files.len() - missing;
    tokio::spawn(download_task(call, handle, dir, plan, limit));
    Ok(json!({
        "transfer_id": id, "job_id": job_id, "to": to, "files": missing,
        "already_there": already_there, "bytes": bytes, "waiting_for_approval": waiting,
        "next": "poll render_network_transfer_status until it is done (no message comes on a \
                 cloud machine)",
    }))
}

async fn download_task(
    call: NodeCall,
    handle: TransferHandle,
    dir: PathBuf,
    plan: DownloadPlan,
    limit: u64,
) {
    let transfers = &call.transfers;
    let fetched = run_download(
        transfers.mover(),
        &dir,
        &plan.files,
        limit,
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

/// `render_network_transfer_status` on a machine: its own transfers.
///
/// # Errors
/// A bad id, or one this agent has no transfer by.
pub fn status(transfers: &Transfers, agent: &str, args: &Value) -> Result<Value, String> {
    status_of(transfers, agent, args).map_err(|e| e.to_string())
}
