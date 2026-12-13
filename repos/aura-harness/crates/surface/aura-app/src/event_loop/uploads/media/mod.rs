//! Generated media in Aura's media store (aura-api's `/v1/media`): the
//! `publish_media` tool that keeps a local agent's video, sound, image or
//! glTF model there, and fetching one an `aura-media:` link in the chat
//! names, so it plays on any of the user's devices.
//!
//! The app holds no Blob token: it calls aura-api signed in as the user
//! ([`super::api`]). A fetched file is kept in `<data dir>/media-cache/
//! <media id>/<name>`; stored media never changes, so a file there is
//! played as it is. It lands there whole or not at all
//! (`UploadApi::fetch_media`). A cloud agent's machine has no zID
//! sign-in, so the tool is a local agent's only.

#[cfg(test)]
mod tests;

use super::super::subagents::lock;
use super::super::{AgentHub, HubLink, LoopState};
use async_trait::async_trait;
use aura_core_types::media::MediaLink;
use aura_core_types::time::now_ms;
use aura_core_types::{ToolDefinition, ToolResult};
use aura_exec_tools::{Tool, ToolContext, ToolError};
use aura_ui::events::MediaFetched;
use aura_ui::UiCommand;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::info;

/// The tool's name.
pub(crate) const PUBLISH_MEDIA_TOOL_NAME: &str = "publish_media";

/// Folder of the data dir that keeps media fetched from the store.
const MEDIA_CACHE_FOLDER: &str = "media-cache";

const DESCRIPTION: &str = "Keep a video, sound, image or 3D model file you made in Aura's media \
store, so the user can play it in the app from any device. Call it right after you generate or \
render media (MP4, MOV, WebM, MKV, MP3, M4A, WAV, Ogg, FLAC, PNG, JPEG, GIF, WebP or GLB, at most \
256 MiB), then put the Markdown link it returns in your reply or channel post: a path to a file \
on your machine plays only where that file is.";

#[derive(Debug, Deserialize)]
struct PublishArgs {
    path: String,
}

/// The tool's definition.
pub(crate) fn definition() -> ToolDefinition {
    ToolDefinition::new(
        PUBLISH_MEDIA_TOOL_NAME,
        DESCRIPTION,
        serde_json::json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "The media file, relative to your workspace."
                }
            },
            "required": ["path"]
        }),
    )
}

/// Add `publish_media` to `tools` once the app is connected to aura-api.
pub(crate) fn offer_tool(hub: &AgentHub, tools: &mut Vec<ToolDefinition>) {
    let connected = hub.inbox.uploads_api.get().is_some();
    if connected && !tools.iter().any(|t| t.name == PUBLISH_MEDIA_TOOL_NAME) {
        tools.push(definition());
    }
}

/// What a published file's link looks like in a message: a Markdown link
/// named after the file.
pub(crate) fn markdown_link(link: &MediaLink) -> String {
    let name = link.name.replace(['[', ']'], "");
    format!("[{name}]({link})")
}

/// `publish_media` for the agents running on this computer.
pub struct PublishMediaTool {
    link: HubLink,
}

impl PublishMediaTool {
    #[must_use]
    pub fn new(link: HubLink) -> Self {
        Self { link }
    }
}

#[async_trait]
impl Tool for PublishMediaTool {
    fn name(&self) -> &str {
        PUBLISH_MEDIA_TOOL_NAME
    }

    fn definition(&self) -> ToolDefinition {
        definition()
    }

    async fn execute(
        &self,
        ctx: &ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let args: PublishArgs = serde_json::from_value(args)
            .map_err(|e| ToolError::InvalidArguments(format!("{PUBLISH_MEDIA_TOOL_NAME}: {e}")))?;
        let file = ctx.sandbox.resolve_existing(&args.path)?;
        let failure = |why: String| {
            Ok(ToolResult::failure(
                PUBLISH_MEDIA_TOOL_NAME,
                format!("{PUBLISH_MEDIA_TOOL_NAME}: {why}"),
            ))
        };
        let api = self
            .link
            .hub()
            .and_then(|hub| hub.inbox.uploads_api.get().cloned());
        let Some(api) = api else {
            return failure("Aura's media store is not connected in this app".to_string());
        };
        match api.publish_media(&file, now_ms()).await {
            Ok(published) => {
                info!(
                    media_id = published.link.media_id.as_str(),
                    bytes = published.bytes,
                    "Media published"
                );
                let said = format!(
                    "Kept in Aura's media store ({}, {} bytes). Put this link in your reply or \
                     channel post so the user can play it from any device: {}",
                    published.format.label(),
                    published.bytes,
                    markdown_link(&published.link)
                );
                Ok(ToolResult::success(PUBLISH_MEDIA_TOOL_NAME, said))
            }
            Err(error) => failure(error.to_string()),
        }
    }
}

/// Fetch the media `link` names for the UI, answering with
/// [`UiCommand::MediaFetched`].
pub(crate) fn fetch_for_ui(state: &LoopState<'_>, link: String) {
    let hub = Arc::clone(&state.hub);
    let commands = state.commands.clone();
    tokio::spawn(async move {
        let result = fetch(&hub, &link).await;
        // The UI may have gone; nobody is left to tell.
        let _ = commands
            .send(UiCommand::MediaFetched(MediaFetched { link, result }))
            .await;
    });
}

/// Where the media `link` names is on this computer: the cache's copy,
/// fetched first when there is none.
async fn fetch(hub: &AgentHub, link: &str) -> Result<PathBuf, String> {
    let media = MediaLink::parse(link).ok_or("it is not a link to Aura's media store")?;
    let cache = cache_path(lock(&hub.registry).data_dir(), &media);
    if tokio::fs::metadata(&cache)
        .await
        .is_ok_and(|meta| meta.is_file())
    {
        return Ok(cache);
    }
    let api = hub
        .inbox
        .uploads_api
        .get()
        .cloned()
        .ok_or("Aura's media store is not connected in this app")?;
    api.fetch_media(&media, &cache)
        .await
        .map_err(|error| error.to_string())?;
    Ok(cache)
}

/// Where the media `link` names is kept once fetched into `data_dir`.
/// Its id and name are one plain path component each ([`MediaLink`]).
pub(crate) fn cache_path(data_dir: &Path, link: &MediaLink) -> PathBuf {
    data_dir
        .join(MEDIA_CACHE_FOLDER)
        .join(link.media_id.as_str())
        .join(&link.name)
}
