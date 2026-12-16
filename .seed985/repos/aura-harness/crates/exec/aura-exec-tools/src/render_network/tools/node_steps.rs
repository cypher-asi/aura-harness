//! The hub's half of a cloud machine's transfer (phase R4).
//!
//! The bytes live on the machine, so the machine moves them; the hub
//! only makes the calls that need the token and keeps its limits. A
//! cloud call of `upload_scene` or `download_outputs` therefore carries
//! a `node` step:
//!
//! - upload `{"step": "plan", "request": UploadRequest}`: the request is
//!   checked against `max_upload_gb`, then Render's plan is checked and
//!   answered, presigned URLs included;
//! - upload `{"step": "finish", "upload_id", "parts": [PartReceipt]}`:
//!   the upload is finished and the scene answered;
//! - download `{"step": "plan", "offset"}`: a page of the job's
//!   approved files, the count of all, how many wait for approval, and
//!   the download limit.
//!
//! A cloud call without a step comes from a machine whose aura predates
//! R4, and is refused asking for an update. A local call with one is
//! refused: only machines run steps.

use super::transfer::{plan_download, plan_upload};
use super::{args, RenderOp, RenderSession};
use crate::render_network::transfer::{PartReceipt, UploadRequest};
use crate::render_network::RenderError;
use serde_json::{json, Value};

/// The argument that carries a step.
pub(crate) const NODE_KEY: &str = "node";

/// Files in one page of a download plan.
pub(crate) const OUTPUT_PAGE: usize = 200;

/// The largest answer a step may give: under the hub's 256 KiB result
/// limit for calls from cloud machines, with room for the envelope.
const MAX_STEP_ANSWER: usize = 240 * 1024;

/// Why a cloud call without a step is refused.
const OUTDATED: &str = "this machine's aura is older than the app's: Render Network transfers \
     from cloud machines run on the machine. Update this machine's aura (the app updates it when \
     it next starts a turn), then try again";

/// Whether `args` carry a step.
pub(super) fn has_step(args: &Value) -> bool {
    args.get(NODE_KEY).is_some()
}

/// The step in `args`, or why there is none.
fn step<'a>(tool: &str, args: &'a Value) -> Result<(&'a Value, &'a str), RenderError> {
    let step = args
        .get(NODE_KEY)
        .ok_or_else(|| RenderError::invalid(tool, OUTDATED))?;
    let name = step.get("step").and_then(Value::as_str).unwrap_or("");
    Ok((step, name))
}

fn unknown_step(tool: &str, name: &str) -> RenderError {
    RenderError::invalid(tool, format!("unknown transfer step {name:?}"))
}

/// `answer`, if it fits what a machine can be sent.
fn fitting(tool: &str, answer: Value, too_big: &str) -> Result<Value, RenderError> {
    let size = serde_json::to_vec(&answer).map_or(usize::MAX, |bytes| bytes.len());
    if size > MAX_STEP_ANSWER {
        return Err(RenderError::transfer_limit(tool, too_big));
    }
    Ok(answer)
}

/// `upload_scene` for a cloud machine: a step of its upload.
pub(super) async fn upload(session: &RenderSession, args: &Value) -> Result<Value, RenderError> {
    let tool = RenderSession::tool(RenderOp::UploadScene);
    let (step, name) = step(&tool, args)?;
    match name {
        "plan" => {
            let request: UploadRequest = serde_json::from_value(step["request"].clone())
                .map_err(|e| RenderError::invalid(&tool, format!("the upload request: {e}")))?;
            let limit = session.transfer_limits.max_upload_bytes;
            if request.size > limit {
                return Err(RenderError::transfer_limit(
                    &tool,
                    format!(
                        "the archive is {} bytes and uploads are limited to {limit} \
                         (max_upload_gb)",
                        request.size
                    ),
                ));
            }
            let plan = plan_upload(session, &request).await?;
            let too_big = "the upload has too many parts to send to a cloud machine in one \
                           answer (about 25 GB at most); upload it from the app's computer";
            fitting(&tool, json!({ "plan": plan }), too_big)
        }
        "finish" => {
            let upload_id = args::id(&tool, step, "upload_id")?;
            let parts: Vec<PartReceipt> = serde_json::from_value(step["parts"].clone())
                .map_err(|e| RenderError::invalid(&tool, format!("the part receipts: {e}")))?;
            let scene = session
                .api
                .finish_upload(&session.token, &upload_id, &parts)
                .await?;
            Ok(json!({ "scene": scene }))
        }
        other => Err(unknown_step(&tool, other)),
    }
}

/// `download_outputs` for a cloud machine: a page of its plan.
pub(super) async fn download(session: &RenderSession, args: &Value) -> Result<Value, RenderError> {
    let tool = RenderSession::tool(RenderOp::DownloadOutputs);
    let (step, name) = step(&tool, args)?;
    if name != "plan" {
        return Err(unknown_step(&tool, name));
    }
    let job_id = args::id(&tool, args, "job_id")?;
    let offset = step
        .get("offset")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0);
    let (plan, waiting) = plan_download(session, &tool, &job_id).await?;
    let total = plan.files.len();
    let page: Vec<_> = plan
        .files
        .into_iter()
        .skip(offset)
        .take(OUTPUT_PAGE)
        .collect();
    let answer = json!({
        "job_id": job_id,
        "files": page,
        "total": total,
        "waiting_for_approval": waiting,
        "max_download_bytes": session.transfer_limits.max_download_bytes,
    });
    fitting(
        &tool,
        answer,
        "a page of the job's files is too large to send to a cloud machine",
    )
}
