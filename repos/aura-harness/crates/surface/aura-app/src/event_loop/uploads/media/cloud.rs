//! The media tools of a cloud member, run on the hub that placed it.
//!
//! The machine holds no zID token and no service key, so it can reach
//! neither aura-api nor aura-gateway itself. Its `publish_media` and
//! `generate_*` calls come here as hub tools, over its authenticated
//! link, and go out signed in as the user who owns the hub:
//!
//! - `publish_media` copies the file off the machine one part at a time
//!   (`CloudHub::read_file_part`, at most [`MAX_FILE_PART`] a call) into
//!   a folder of its own under the media cache, publishes it and moves it
//!   into the cache under its link.
//! - `generate_*` generate here and keep the result the same way; a 3D
//!   model's source image is read off the machine when it is a path.
//!
//! Invariants: a path is read only under the machine's workspace (the
//! node and `CloudHub` both check), at most [`MAX_MEDIA_BYTES`], and only
//! when its extension names a media format; the incoming copy is removed
//! whether or not publishing worked.

use super::generate::{self, generate_into, image_data_url, is_image_url, MAX_SOURCE_IMAGE};
use super::{
    clear_incoming, clear_incoming_dir, definition as publish_definition, incoming_dir,
    incoming_path, publish, published_text, Placed, PUBLISH_MEDIA_TOOL_NAME,
};
use crate::event_loop::subagents::lock;
use crate::event_loop::AgentHub;
use async_trait::async_trait;
use aura_core_protocol::cloud::HubTool;
use aura_core_types::media::MediaFormat;
use aura_core_types::{AgentId, ToolDefinition};
use aura_engine_cloud::hub::node_client::{FilePart, MAX_FILE_PART};
use aura_engine_cloud::hub::CloudHub;
use aura_engine_cloud::machine_env::WORKSPACE_DIR;
use aura_exec_tools::generation::{parse_args, GenerationKind, GENERATION_TIMEOUT};
use aura_exec_tools::uploads::MAX_MEDIA_BYTES;
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

/// How long the hub gives `publish_media`: 256 MiB both ways.
const PUBLISH_TIMEOUT_MS: u64 = 15 * 60 * 1000;

/// Whether `tool` is one of the media hub tools.
pub(crate) fn is_media_hub_tool(tool: &str) -> bool {
    tool == PUBLISH_MEDIA_TOOL_NAME || GenerationKind::of_tool(tool).is_some()
}

/// The media tools a placed member gets: `publish_media` once the app is
/// connected to aura-api, the generate tools once it is to aura-gateway.
pub(crate) fn hub_tools(hub: &AgentHub) -> Vec<HubTool> {
    if hub.inbox.uploads_api.get().is_none() {
        return Vec::new();
    }
    let generate_ms = u64::try_from(GENERATION_TIMEOUT.as_millis()).unwrap_or(u64::MAX) + 300_000;
    let mut tools = vec![hub_tool(publish_definition(), PUBLISH_TIMEOUT_MS)];
    if hub.inbox.generation_api.get().is_some() {
        tools.extend(
            GenerationKind::ALL.map(|kind| hub_tool(generate::definition(kind), generate_ms)),
        );
    }
    tools
}

fn hub_tool(definition: ToolDefinition, timeout_ms: u64) -> HubTool {
    HubTool {
        name: definition.name,
        description: definition.description,
        input_schema: definition.input_schema,
        read_only: false,
        timeout_ms,
        node_transfer: None,
    }
}

/// Run media hub tool `tool` for `member`, placed on `cloud`.
pub(crate) async fn hub_call(
    hub: &AgentHub,
    cloud: &CloudHub,
    member: AgentId,
    tool: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let said = match GenerationKind::of_tool(tool) {
        Some(kind) => generate_for(hub, cloud, member, kind, &args).await,
        None => publish_for(hub, cloud, member, &args).await,
    }
    .map_err(|why| format!("{tool}: {why}"))?;
    Ok(serde_json::json!({ "text": said }))
}

/// `publish_media` for a cloud member: its file, copied here.
async fn publish_for(
    hub: &AgentHub,
    cloud: &CloudHub,
    member: AgentId,
    args: &serde_json::Value,
) -> Result<String, String> {
    let path = args
        .get("path")
        .and_then(serde_json::Value::as_str)
        .ok_or("path is required")?;
    let name = Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|_| MediaFormat::of_path(Path::new(path)).is_some())
        .ok_or("the file is not a video, sound, image or glTF model Aura keeps")?;
    let incoming = incoming_path(lock(&hub.registry).data_dir(), name);
    let copied = copy_off_machine(cloud, member, path, &incoming, MAX_MEDIA_BYTES).await;
    let published = match copied {
        Ok(_) => publish(hub, &incoming, Placed::Move).await,
        Err(why) => Err(why),
    };
    clear_incoming(&incoming).await;
    Ok(published_text(&published?))
}

/// A generate tool for a cloud member: made and kept here.
async fn generate_for(
    hub: &AgentHub,
    cloud: &CloudHub,
    member: AgentId,
    kind: GenerationKind,
    args: &serde_json::Value,
) -> Result<String, String> {
    let args = parse_args(kind, args)?;
    let api = hub
        .inbox
        .generation_api
        .get()
        .cloned()
        .ok_or("media generation is not connected on the hub")?;
    let data_dir = lock(&hub.registry).data_dir().to_path_buf();
    let image = match args.image.as_deref() {
        Some(image) if !is_image_url(image) => {
            Some(machine_image(cloud, member, image, &data_dir).await?)
        }
        other => other.map(str::to_string),
    };
    let folder = incoming_dir(&data_dir);
    let result = match generate_into(&api, &args, image, &folder).await {
        Ok(file) => publish(hub, &file, Placed::Move).await,
        Err(why) => Err(why),
    };
    clear_incoming_dir(&folder).await;
    Ok(format!(
        "{} The file was made on the hub, not on your machine.",
        published_text(&result?)
    ))
}

/// The source image `path` on `member`'s machine, as a `data:` URL.
async fn machine_image(
    cloud: &CloudHub,
    member: AgentId,
    path: &str,
    data_dir: &Path,
) -> Result<String, String> {
    let incoming = incoming_path(data_dir, "source");
    let copied = copy_off_machine(cloud, member, path, &incoming, MAX_SOURCE_IMAGE).await;
    let read = match copied {
        Ok(_) => tokio::fs::read(&incoming).await.map_err(|e| e.to_string()),
        Err(why) => Err(why),
    };
    clear_incoming(&incoming).await;
    image_data_url(&read?).map_err(|why| format!("image {path}: {why}"))
}

/// Where the parts of one file come from.
#[async_trait]
pub(super) trait PartSource: Sync {
    /// At most [`MAX_FILE_PART`] bytes from `offset`, and the file's size.
    async fn part(&self, offset: u64) -> Result<FilePart, String>;
}

/// A file on a member's machine.
struct MachineFile<'a> {
    cloud: &'a CloudHub,
    member: AgentId,
    path: PathBuf,
}

#[async_trait]
impl PartSource for MachineFile<'_> {
    async fn part(&self, offset: u64) -> Result<FilePart, String> {
        self.cloud
            .read_file_part(self.member, &self.path, offset, MAX_FILE_PART)
            .await
            .map_err(|e| e.to_string())
    }
}

/// Copy `path`, under `member`'s workspace, off its machine to `dest`,
/// at most `limit` bytes. Returns its size.
async fn copy_off_machine(
    cloud: &CloudHub,
    member: AgentId,
    path: &str,
    dest: &Path,
    limit: u64,
) -> Result<u64, String> {
    let source = MachineFile {
        cloud,
        member,
        path: machine_path(path),
    };
    copy_parts(&source, path, dest, limit).await
}

/// Copy the file `source` gives, `shown` as `path`, to `dest`, at most
/// `limit` bytes, part by part. Returns its size. A file whose size
/// changes, or that gives no bytes before its end, is refused.
pub(super) async fn copy_parts(
    source: &dyn PartSource,
    path: &str,
    dest: &Path,
    limit: u64,
) -> Result<u64, String> {
    let first = source.part(0).await?;
    let size = first.file_size;
    if size == 0 {
        return Err(format!("{path} is empty"));
    }
    if size > limit {
        return Err(format!("{path} is over {} MiB", limit / (1024 * 1024)));
    }
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| e.to_string())?;
    }
    let mut file = tokio::fs::File::create(dest)
        .await
        .map_err(|e| e.to_string())?;
    let changed = || format!("{path} changed while it was copied");
    let (mut written, mut part) = (0u64, first);
    loop {
        if part.file_size != size || part.bytes.is_empty() {
            return Err(changed());
        }
        if written + part.bytes.len() as u64 > size {
            return Err(changed());
        }
        file.write_all(&part.bytes)
            .await
            .map_err(|e| e.to_string())?;
        written += part.bytes.len() as u64;
        if written == size {
            break;
        }
        part = source.part(written).await?;
    }
    file.flush().await.map_err(|e| e.to_string())?;
    Ok(size)
}

/// `path` as the machine has it: under its workspace when relative. An
/// absolute path is kept, and refused unless it is under the workspace.
pub(super) fn machine_path(path: &str) -> PathBuf {
    Path::new(WORKSPACE_DIR).join(path)
}

#[cfg(test)]
mod tests;
