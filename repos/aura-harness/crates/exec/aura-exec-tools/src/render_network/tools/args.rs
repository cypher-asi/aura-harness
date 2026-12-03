//! Reading and checking tool arguments.

use crate::render_network::api::{FrameRange, FrameSelection, JobRequest, Renderer, Tier};
use crate::render_network::RenderError;
use serde_json::Value;

/// Longest id accepted for a scene or job.
const MAX_ID_LEN: usize = 128;

/// Most frames one `approve_frames` call may list.
const MAX_LISTED_FRAMES: usize = 1000;

/// A required, non-empty string argument.
pub(super) fn string(tool: &str, args: &Value, name: &str) -> Result<String, RenderError> {
    optional_string(tool, args, name)?
        .ok_or_else(|| RenderError::invalid(tool, format!("`{name}` is required")))
}

/// An optional string argument; empty counts as absent.
pub(super) fn optional_string(
    tool: &str,
    args: &Value,
    name: &str,
) -> Result<Option<String>, RenderError> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let s = s.trim();
            Ok((!s.is_empty()).then(|| s.to_string()))
        }
        Some(_) => Err(RenderError::invalid(
            tool,
            format!("`{name}` must be a string"),
        )),
    }
}

/// An optional whole number argument that fits a `u32`.
pub(super) fn optional_u32(
    tool: &str,
    args: &Value,
    name: &str,
) -> Result<Option<u32>, RenderError> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| RenderError::invalid(tool, format!("`{name}` must be a whole number"))),
    }
}

/// A required whole number argument that fits a `u32`.
fn u32_arg(tool: &str, args: &Value, name: &str) -> Result<u32, RenderError> {
    optional_u32(tool, args, name)?
        .ok_or_else(|| RenderError::invalid(tool, format!("`{name}` is required")))
}

/// An optional positive number argument.
pub(super) fn optional_positive(
    tool: &str,
    args: &Value,
    name: &str,
) -> Result<Option<f64>, RenderError> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite() && *n > 0.0)
            .map(Some)
            .ok_or_else(|| {
                RenderError::invalid(tool, format!("`{name}` must be a number above 0"))
            }),
    }
}

/// An optional boolean argument.
fn optional_bool(tool: &str, args: &Value, name: &str) -> Result<Option<bool>, RenderError> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_bool()
            .map(Some)
            .ok_or_else(|| RenderError::invalid(tool, format!("`{name}` must be true or false"))),
    }
}

/// A required scene or job id: letters, digits, `-` and `_` only, so a
/// backend can put it in a URL path safely.
pub(super) fn id(tool: &str, args: &Value, name: &str) -> Result<String, RenderError> {
    let value = string(tool, args, name)?;
    let valid = value.len() <= MAX_ID_LEN
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !valid {
        return Err(RenderError::invalid(
            tool,
            format!("`{name}` must be a Render id (letters, digits, - and _)"),
        ));
    }
    Ok(value)
}

fn tier(tool: &str, args: &Value) -> Result<Tier, RenderError> {
    let name = string(tool, args, "tier")?;
    Tier::parse(&name)
        .ok_or_else(|| RenderError::invalid(tool, "`tier` must be economy or priority"))
}

pub(super) fn renderer(tool: &str, args: &Value) -> Result<Option<Renderer>, RenderError> {
    optional_string(tool, args, "renderer")?
        .map(|name| {
            Renderer::parse(&name).ok_or_else(|| {
                RenderError::invalid(tool, "`renderer` must be cycles, octane or redshift")
            })
        })
        .transpose()
}

fn frames(tool: &str, args: &Value) -> Result<FrameRange, RenderError> {
    let first = u32_arg(tool, args, "first_frame")?;
    let last = u32_arg(tool, args, "last_frame")?;
    if last < first {
        return Err(RenderError::invalid(
            tool,
            "`last_frame` is before `first_frame`",
        ));
    }
    Ok(FrameRange { first, last })
}

fn resolution(tool: &str, args: &Value) -> Result<Option<(u32, u32)>, RenderError> {
    match (
        optional_u32(tool, args, "width")?,
        optional_u32(tool, args, "height")?,
    ) {
        (None, None) => Ok(None),
        (Some(width), Some(height)) if width > 0 && height > 0 => Ok(Some((width, height))),
        _ => Err(RenderError::invalid(
            tool,
            "give both `width` and `height` above 0, or neither",
        )),
    }
}

/// The job `args` describe. `scene_id` is required when `needs_scene`
/// (`create_job`); `estimate` may leave it out.
pub(super) fn job_request(
    tool: &str,
    args: &Value,
    needs_scene: bool,
) -> Result<JobRequest, RenderError> {
    let scene_id = if needs_scene || optional_string(tool, args, "scene_id")?.is_some() {
        id(tool, args, "scene_id")?
    } else {
        String::new()
    };
    Ok(JobRequest {
        scene_id,
        target: optional_string(tool, args, "target")?,
        renderer: renderer(tool, args)?,
        frames: frames(tool, args)?,
        resolution: resolution(tool, args)?,
        tier: tier(tool, args)?,
        max_gpus: optional_u32(tool, args, "gpus")?.unwrap_or(1),
        min_vram_gb: optional_u32(tool, args, "min_vram_gb")?,
        auto_approve: optional_bool(tool, args, "auto_approve")?.unwrap_or(false),
    })
}

/// `frames`: `"all"` or a list of frame numbers.
pub(super) fn frame_selection(tool: &str, args: &Value) -> Result<FrameSelection, RenderError> {
    let bad = || RenderError::invalid(tool, "`frames` must be \"all\" or a list of frame numbers");
    match args.get("frames") {
        Some(Value::String(s)) if s.trim().eq_ignore_ascii_case("all") => Ok(FrameSelection::All),
        Some(Value::Array(items)) if !items.is_empty() && items.len() <= MAX_LISTED_FRAMES => items
            .iter()
            .map(|item| {
                item.as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(bad)
            })
            .collect::<Result<Vec<u32>, RenderError>>()
            .map(FrameSelection::Frames),
        _ => Err(bad()),
    }
}
