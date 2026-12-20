//! Turning a [`UserMessage`] and its attachments into a model [`Message`].

pub(crate) mod stored;
pub(crate) use stored::received_uploads;
#[cfg(test)]
mod tests;

use crate::protocol::{ErrorMsg, MessageAttachment, UserMessage};
use aura_core_types::attachments::{with_attachments_note, AttachmentRef};
use aura_core_types::ErrorChain;
use aura_exec_tools::net_guard;
use aura_exec_tools::uploads::UploadStore;
use aura_model::{ContentBlock, ImageSource, Message, Role};
use base64::Engine;
use std::path::Path;
use std::sync::OnceLock;
use tracing::warn;

/// A turn's user message, and the attachments the record keeps with it.
#[derive(Debug)]
pub(super) struct UserTurn {
    pub message: Message,
    pub attachments: Vec<AttachmentRef>,
}

/// Build the user `Message` for a turn, inlining usable attachments and
/// writing those sent with an upload id to `workspace` (see [`stored`]),
/// the ones that came ahead of the message taken from `received`.
///
/// # Errors
/// When the stored attachments are refused (see [`stored::store_all`]).
pub(super) async fn build_user_message(
    msg: &UserMessage,
    workspace: &Path,
    received: &UploadStore,
) -> Result<UserTurn, ErrorMsg> {
    let attachments = msg.attachments.as_deref().unwrap_or_default();
    let (kept, inlined): (Vec<_>, Vec<_>) = attachments.iter().partition(|a| stored::is_stored(a));
    let stored = if kept.is_empty() {
        stored::Stored::default()
    } else {
        stored::store_all(workspace, received, &kept).await?
    };
    let text = with_attachments_note(&msg.content, &stored.refs);
    let mut blocks = stored.images;
    if !text.is_empty() {
        blocks.push(ContentBlock::text(&text));
    }
    blocks.extend(inline_blocks(&inlined).await);
    let message = if blocks.is_empty() {
        Message::user(&msg.content)
    } else {
        Message::new(Role::User, blocks)
    };
    Ok(UserTurn {
        message,
        attachments: stored.refs,
    })
}

/// The content blocks of attachments sent inline: images, and text files
/// as `[File: name]` blocks.
async fn inline_blocks(attachments: &[&MessageAttachment]) -> Vec<ContentBlock> {
    // Image AND text attachments both reach the model. The previous
    // image-only filter silently dropped text files (`.md`, `.json`,
    // `.sql`, source code from `@`-mentions, etc.), so the agent
    // saw bare text and reported "no file attached". Text payloads
    // are inlined as a `[File: name]\n\n<contents>` text block so
    // the model has a clear content boundary — same shape the
    // frontend uses for the optimistic chat preview, see
    // `interface/src/hooks/attachment-helpers.ts`. A block that fails to
    // materialize (decode error, S3 fetch failure) is skipped.
    let mut blocks = Vec::new();
    for att in attachments
        .iter()
        .filter(|a| a.type_ == "image" || a.type_ == "text")
    {
        if let Some(block) = attachment_block(att).await {
            blocks.push(block);
        }
    }
    blocks
}

/// Materialize one attachment as a content block; `None` skips it.
async fn attachment_block(att: &MessageAttachment) -> Option<ContentBlock> {
    let payload_b64 = attachment_payload(att).await?;
    if att.type_ == "image" {
        Some(ContentBlock::Image {
            source: ImageSource {
                source_type: "base64".into(),
                media_type: att.media_type.clone(),
                data: payload_b64,
            },
        })
    } else {
        let decoded = decode_text_attachment(att, &payload_b64)?;
        let header = att.name.as_deref().unwrap_or("document");
        Some(ContentBlock::text(format!("[File: {header}]\n\n{decoded}")))
    }
}

/// Pull the base64 payload from inline `data` first, falling back to a
/// fetch from `source_url` (S3) when the sender chose the URL-only path.
async fn attachment_payload(att: &MessageAttachment) -> Option<String> {
    if let Some(ref url) = att.source_url {
        if att.data.is_empty() {
            return match fetch_attachment_data(url).await {
                Ok(data) => Some(data),
                Err(e) => {
                    warn!(url = %url, error = %e, "Failed to fetch attachment from URL, skipping");
                    None
                }
            };
        }
    }
    Some(att.data.clone())
}

fn decode_text_attachment(att: &MessageAttachment, payload_b64: &str) -> Option<String> {
    match base64::engine::general_purpose::STANDARD.decode(payload_b64) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(s) => Some(s),
            Err(e) => {
                warn!(name = ?att.name, error = %e, "Skipping non-UTF-8 text attachment");
                None
            }
        },
        Err(e) => {
            warn!(name = ?att.name, error = %e, "Skipping text attachment with invalid base64");
            None
        }
    }
}

/// Fetch attachment content from a URL (e.g. S3) and return as base64.
///
/// Only HTTPS URLs on public addresses are accepted, so a sender cannot
/// point the node at a local or internal service.
async fn fetch_attachment_data(url: &str) -> Result<String, String> {
    if !url.starts_with("https://") {
        return Err("Only HTTPS URLs are allowed".into());
    }
    let parsed = reqwest::Url::parse(url).map_err(|e| format!("invalid URL: {e}"))?;
    net_guard::check_host(&parsed).map_err(|e| e.to_string())?;
    let bytes = attachment_client()?
        .get(parsed)
        .send()
        .await
        .map_err(|e| format!("fetch failed: {}", ErrorChain(&e)))?
        .bytes()
        .await
        .map_err(|e| format!("read failed: {}", ErrorChain(&e)))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(&bytes))
}

fn attachment_client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            net_guard::public_client_builder()
                .build()
                .map_err(|e| format!("no HTTP client: {}", ErrorChain(&e)))
        })
        .as_ref()
        .map_err(Clone::clone)
}
