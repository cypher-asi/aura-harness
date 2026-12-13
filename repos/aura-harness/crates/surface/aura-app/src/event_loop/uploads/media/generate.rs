//! `generate_image`, `generate_video` and `generate_3d_model`: media
//! made through aura-gateway's providers, signed in as the user, saved
//! and kept in Aura's media store so it plays from a chat link.
//!
//! A member on this computer gets the file in its workspace under
//! [`GENERATED_DIR`], and the link. A cloud member's call runs on the
//! hub (`super::cloud`), which keeps the file in its media cache.

use super::{publish, published_text, Placed};
use crate::event_loop::{AgentHub, HubLink};
use async_trait::async_trait;
use aura_core_types::media::{MediaFormat, MediaKind};
use aura_core_types::time::now_ms;
use aura_core_types::{ToolDefinition, ToolResult};
use aura_exec_tools::generation::{
    format_of_url, parse_args, GenerationApi, GenerationArgs, GenerationKind,
};
use aura_exec_tools::{Tool, ToolContext, ToolError};
use base64::Engine as _;
use serde_json::json;
use std::path::{Path, PathBuf};

/// The workspace folder a local member's generated media is saved in.
pub(crate) const GENERATED_DIR: &str = "generated";

/// The largest source image a 3D model is made from: 10 MiB.
pub(super) const MAX_SOURCE_IMAGE: u64 = 10 * 1024 * 1024;

/// The tool definition of `kind`'s generate tool.
pub(crate) fn definition(kind: GenerationKind) -> ToolDefinition {
    let (description, properties, required) = match kind {
        GenerationKind::Image => (
            "Generate an image from a prompt (OpenAI GPT Image, or Gemini when the gateway \
             picks it). It is kept in Aura's media store; put the link it returns in your reply \
             or channel post so the user sees it in the app.",
            json!({
                "prompt": {"type": "string", "description": "What to draw."},
                "size": {"type": "string", "enum": ["1024x1024", "1536x1024", "1024x1536", "auto"]},
                "quality": {"type": "string", "enum": ["low", "medium", "high", "auto"]},
                "name": {"type": "string", "description": "A short file name, without extension."}
            }),
            json!(["prompt"]),
        ),
        GenerationKind::Video => (
            "Generate a short video clip from a prompt (Google Veo 3.1 Fast by default, with \
             sound). It takes a few minutes. It is kept in Aura's media store; put the link it \
             returns in your reply or channel post so the user can play it in the app.",
            json!({
                "prompt": {"type": "string", "description": "What happens in the clip."},
                "aspect_ratio": {"type": "string", "enum": ["16:9", "9:16"]},
                "duration_seconds": {"type": "integer", "minimum": 4, "maximum": 12},
                "resolution": {"type": "string", "enum": ["720p", "1080p"]},
                "generate_audio": {"type": "boolean"},
                "name": {"type": "string", "description": "A short file name, without extension."}
            }),
            json!(["prompt"]),
        ),
        GenerationKind::Model => (
            "Generate a 3D model (GLB) from an image (Tripo). Give a PNG, JPEG or WebP in your \
             workspace, or an https URL. It is kept in Aura's media store; put the link it \
             returns in your reply or channel post.",
            json!({
                "image": {"type": "string", "description": "Workspace path or https URL of the image."},
                "prompt": {"type": "string", "description": "Optional notes on the model."},
                "name": {"type": "string", "description": "A short file name, without extension."}
            }),
            json!(["image"]),
        ),
    };
    ToolDefinition::new(
        kind.tool_name(),
        description,
        json!({"type": "object", "properties": properties, "required": required}),
    )
}

/// The file name a result of `args` in `format` is saved as: its stem
/// and the time, so two results never share a name.
pub(super) fn result_name(args: &GenerationArgs, format: MediaFormat) -> String {
    format!("{}-{}.{}", args.stem, now_ms(), format.extension())
}

/// Whether `image` is a URL the gateway fetches itself.
pub(super) fn is_image_url(image: &str) -> bool {
    image.starts_with("https://")
}

/// `bytes`, a source image, as a `data:` URL the gateway takes.
///
/// # Errors
/// When it isn't a PNG, JPEG or WebP (by its bytes) or is over
/// [`MAX_SOURCE_IMAGE`].
pub(super) fn image_data_url(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() as u64 > MAX_SOURCE_IMAGE {
        return Err("the image is over 10 MiB".to_string());
    }
    let format = [MediaFormat::Png, MediaFormat::Jpeg, MediaFormat::WebP]
        .into_iter()
        .find(|format| format.matches(bytes))
        .ok_or("the image must be a PNG, JPEG or WebP")?;
    debug_assert_eq!(format.kind(), MediaKind::Image);
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(format!("data:{};base64,{data}", format.content_type()))
}

/// Generate `args`, with `image` as a 3D model's source, and download
/// the result to `dir`. Returns the file.
pub(super) async fn generate_into(
    api: &GenerationApi,
    args: &GenerationArgs,
    image: Option<String>,
    dir: &Path,
) -> Result<PathBuf, String> {
    let url = api
        .generate(args, image)
        .await
        .map_err(|error| error.to_string())?;
    let file = dir.join(result_name(args, format_of_url(args.kind, &url)));
    api.download(&url, &file)
        .await
        .map_err(|error| error.to_string())?;
    Ok(file)
}

/// A generate tool for the agents running on this computer.
pub struct GenerateMediaTool {
    link: HubLink,
    kind: GenerationKind,
}

impl GenerateMediaTool {
    #[must_use]
    pub fn new(link: HubLink, kind: GenerationKind) -> Self {
        Self { link, kind }
    }

    /// One of each kind.
    #[must_use]
    pub fn all(link: &HubLink) -> Vec<Self> {
        GenerationKind::ALL
            .into_iter()
            .map(|kind| Self::new(link.clone(), kind))
            .collect()
    }
}

#[async_trait]
impl Tool for GenerateMediaTool {
    fn name(&self) -> &str {
        self.kind.tool_name()
    }

    fn definition(&self) -> ToolDefinition {
        definition(self.kind)
    }

    async fn execute(
        &self,
        ctx: &ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let name = self.kind.tool_name();
        let args = parse_args(self.kind, &args)
            .map_err(|why| ToolError::InvalidArguments(format!("{name}: {why}")))?;
        let image = match args.image.as_deref() {
            Some(image) if !is_image_url(image) => Some(workspace_image(ctx, image).await?),
            other => other.map(str::to_string),
        };
        let said = match self.link.hub() {
            Some(hub) => generate_here(&hub, ctx, &args, image).await,
            None => Err("the app is shutting down".to_string()),
        };
        Ok(match said {
            Ok(said) => ToolResult::success(name, said),
            Err(why) => ToolResult::failure(name, format!("{name}: {why}")),
        })
    }
}

/// The workspace image `path` as a `data:` URL.
async fn workspace_image(ctx: &ToolContext, path: &str) -> Result<String, ToolError> {
    let file = ctx.sandbox.resolve_existing(path)?;
    let invalid = |why: String| ToolError::InvalidArguments(format!("image {path}: {why}"));
    let size = tokio::fs::metadata(&file)
        .await
        .map_err(|e| invalid(e.to_string()))?
        .len();
    if size > MAX_SOURCE_IMAGE {
        return Err(invalid("over 10 MiB".to_string()));
    }
    let bytes = tokio::fs::read(&file)
        .await
        .map_err(|e| invalid(e.to_string()))?;
    image_data_url(&bytes).map_err(invalid)
}

/// Generate `args` into the workspace's [`GENERATED_DIR`] and keep the
/// result in the media store. What the agent is told.
async fn generate_here(
    hub: &AgentHub,
    ctx: &ToolContext,
    args: &GenerationArgs,
    image: Option<String>,
) -> Result<String, String> {
    let api = hub
        .inbox
        .generation_api
        .get()
        .cloned()
        .ok_or("media generation is not connected in this app")?;
    let dir = generated_dir(ctx).await.map_err(|e| e.to_string())?;
    let file = generate_into(&api, args, image, &dir).await?;
    let shown = ctx
        .sandbox
        .root()
        .canonicalize()
        .ok()
        .and_then(|root| file.strip_prefix(root).ok().map(Path::to_path_buf))
        .unwrap_or_else(|| file.clone());
    Ok(match publish(hub, &file, Placed::Copy).await {
        Ok(published) => format!(
            "Saved to {}. {}",
            shown.display(),
            published_text(&published)
        ),
        Err(why) => format!(
            "Saved to {}, but not kept in Aura's media store ({why}), so it plays only on this \
             computer.",
            shown.display()
        ),
    })
}

/// The workspace's [`GENERATED_DIR`], made when missing, checked to be
/// inside the workspace once made (a symlink can't lead it out).
async fn generated_dir(ctx: &ToolContext) -> Result<PathBuf, ToolError> {
    let dir = ctx.sandbox.resolve_new(GENERATED_DIR)?;
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| ToolError::InvalidArguments(format!("{GENERATED_DIR}: {e}")))?;
    ctx.sandbox.resolve_existing(GENERATED_DIR)
}
