//! What each Render Network tool tells the model: its description and
//! the JSON schema of its arguments.

use super::RenderOp;
use crate::render_network::SpendLimits;
use serde_json::{json, Map, Value};

/// The description of `op`, with the limits in `limits` spelled out.
pub(super) fn description(op: RenderOp, limits: &SpendLimits) -> String {
    match op {
        RenderOp::Account => {
            "Get the Render Network account: its credit balance (1 credit = 1 EUR) \
             and what jobs created through aura spent this month against the monthly limit."
                .to_string()
        }
        RenderOp::ListScenes => "List scenes uploaded to Render Network, with their renderer, \
             whether they are ready for jobs, and their render targets."
            .to_string(),
        RenderOp::ListJobs => "List Render Network jobs with their state, frames done and cost \
             so far."
            .to_string(),
        RenderOp::JobStatus => "Get one Render Network job: state, frames done, cost so far, \
             and whether it was created through aura."
            .to_string(),
        RenderOp::Estimate => format!(
            "Estimate what a Render Network job would cost in credits, without submitting \
             anything. Uses Render's formula: OctaneBench score x hours per frame x frames x the \
             tier's rate; measure seconds_per_frame by rendering one frame locally at the final \
             quality. An estimate, not a quote. Says whether the job fits the limits \
             ({} credits per job, {} per month).",
            limits.max_credits_per_job, limits.max_credits_per_month
        ),
        RenderOp::TransferStatus => "Where this agent's Render Network uploads and downloads \
             are: bytes and parts done, and how each ended. Transfers are kept in memory only."
            .to_string(),
        RenderOp::UploadScene => "Upload a scene archive from your workspace to Render \
             Network: a .zip of the packed scene and its assets (a Cycles ZIP holds a .blend at \
             its top level, Redshift a .c4d, Octane an .orbx) or an .orbx. Checks the archive, \
             starts the upload in the background and returns a transfer id; follow it with \
             render_network_transfer_status. Spends nothing."
            .to_string(),
        RenderOp::DownloadOutputs => "Download a Render Network job's approved frames into \
             renders/<job id>/ in your workspace, in the background; returns a transfer id. \
             Frames already there are skipped, so running it again resumes. Refused when the \
             frames would pass the download limit or the free disk space."
            .to_string(),
        RenderOp::CancelJob => "Cancel a Render Network job. Frames already rendered are still \
             billed."
            .to_string(),
        RenderOp::CreateJob => create_job_description(limits),
        RenderOp::ApproveFrames => "Approve rendered frames of a job created through aura, so \
             they can be downloaded. Approval may charge credits. Check the frames first."
            .to_string(),
    }
}

fn create_job_description(limits: &SpendLimits) -> String {
    let tiers: Vec<&str> = limits
        .allowed_tiers
        .iter()
        .map(|tier| tier.name())
        .collect();
    format!(
        "Submit a render job on Render Network for an uploaded scene. SPENDS CREDITS, which \
         can't be refunded. Run render_network_estimate first. Refused unless its cost can be \
         estimated and fits: at most {} credits per job, {} credits per month, {} frames, tiers \
         {}, {} GPUs per node, {} GB minimum VRAM, and the balance.",
        limits.max_credits_per_job,
        limits.max_credits_per_month,
        limits.max_frames,
        tiers.join(", "),
        limits.max_gpus,
        limits.max_vram_gb,
    )
}

/// The schema of `op`'s arguments.
pub(super) fn input_schema(op: RenderOp) -> Value {
    match op {
        RenderOp::Account => object(&[], &[]),
        RenderOp::ListScenes | RenderOp::ListJobs => object(&[("limit", limit())], &[]),
        RenderOp::JobStatus | RenderOp::CancelJob | RenderOp::DownloadOutputs => {
            object(&[("job_id", job_id())], &["job_id"])
        }
        RenderOp::TransferStatus | RenderOp::UploadScene => transfer_schema(op),
        RenderOp::Estimate => object(&job_fields(), &["tier", "first_frame", "last_frame"]),
        RenderOp::CreateJob => object(
            &job_fields(),
            &["scene_id", "tier", "first_frame", "last_frame"],
        ),
        RenderOp::ApproveFrames => object(
            &[
                ("job_id", job_id()),
                (
                    "frames",
                    json!({
                        "description": "\"all\", or a list of frame numbers.",
                        "oneOf": [
                            {"type": "string", "enum": ["all"]},
                            {"type": "array", "items": {"type": "integer", "minimum": 0}}
                        ]
                    }),
                ),
            ],
            &["job_id", "frames"],
        ),
    }
}

/// The schema of `transfer_status`, else of `upload_scene`.
fn transfer_schema(op: RenderOp) -> Value {
    match op {
        RenderOp::TransferStatus => object(
            &[(
                "transfer_id",
                string("One transfer's id; all of yours without it."),
            )],
            &[],
        ),
        _ => object(
            &[
                (
                    "path",
                    string("The .zip or .orbx, relative to your workspace."),
                ),
                (
                    "renderer",
                    choice(
                        "The scene's renderer; inferred from the archive when left out.",
                        &["cycles", "octane", "redshift"],
                    ),
                ),
                (
                    "name",
                    string("The scene's name on Render; the file's name by default."),
                ),
            ],
            &["path"],
        ),
    }
}

fn job_fields() -> Vec<(&'static str, Value)> {
    vec![
        (
            "scene_id",
            string("The scene id, from render_network_list_scenes."),
        ),
        (
            "target",
            string("The render target, when the scene has several."),
        ),
        (
            "renderer",
            choice("The scene's renderer.", &["cycles", "octane", "redshift"]),
        ),
        ("first_frame", integer("First frame to render.", 0)),
        ("last_frame", integer("Last frame to render, included.", 0)),
        ("width", integer("Output width in pixels; with height.", 1)),
        ("height", integer("Output height in pixels; with width.", 1)),
        ("tier", choice("Render tier.", &["economy", "priority"])),
        ("gpus", integer("Most GPUs per node (default 1).", 1)),
        (
            "min_vram_gb",
            integer(
                "Minimum node VRAM in GB: economy 3, 6, 8 or 11; priority also 16, 24 or 32.",
                3,
            ),
        ),
        (
            "auto_approve",
            json!({"type": "boolean", "description": "Approve frames without review."}),
        ),
        (
            "seconds_per_frame",
            json!({"type": "number", "exclusiveMinimum": 0,
                   "description": "Seconds one frame takes to render locally at final quality."}),
        ),
        (
            "ob_score",
            json!({"type": "number", "exclusiveMinimum": 0,
                   "description": "OctaneBench score of the machine seconds_per_frame was \
                                   measured on; defaults to the configured one."}),
        ),
    ]
}

fn object(properties: &[(&str, Value)], required: &[&str]) -> Value {
    let properties: Map<String, Value> = properties
        .iter()
        .map(|(name, schema)| ((*name).to_string(), schema.clone()))
        .collect();
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

fn string(description: &str) -> Value {
    json!({"type": "string", "description": description})
}

fn integer(description: &str, minimum: u32) -> Value {
    json!({"type": "integer", "minimum": minimum, "description": description})
}

fn choice(description: &str, choices: &[&str]) -> Value {
    json!({"type": "string", "enum": choices, "description": description})
}

fn job_id() -> Value {
    string("The job id, from render_network_list_jobs.")
}

fn limit() -> Value {
    json!({"type": "integer", "minimum": 1, "maximum": 100,
           "description": "Most items to return (default 20)."})
}
