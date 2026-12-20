//! Attachments sent with an `upload_id`: kept in the agent's workspace at
//! `.aura/uploads/<upload id>/<name>`, the images also given to the
//! model, and listed in a note at the end of the text.
//!
//! An attachment's bytes come in the message (`data`) or, for a file of
//! any size, ahead of it in parts ([`received_uploads`]): files have no
//! size limit (the user's decision; see `aura_core_types::attachments`),
//! and a message's frame does. A file that came in parts is moved from
//! where it was received to the workspace a step at a time, never loaded;
//! only an image the model takes is read.
//!
//! Everything the sender says is checked again here: each name is
//! sanitized and made unique, the upload id must be one, and the
//! message's attachments must pass the limits as a whole (how many),
//! else the message is refused. An image too large for the model is kept
//! as a file, never refused for its size.

use crate::protocol::{ErrorMsg, MessageAttachment};
use aura_core_types::attachments::{
    check_limits, dedupe_names, image_kind, sanitize_file_name, AttachmentKind, AttachmentRef,
    AttachmentSize, UploadId,
};
use aura_exec_tools::uploads::{place_file_in_workspace, place_in_workspace, UploadStore};
use aura_model::{ContentBlock, ImageSource};
use base64::Engine;
use std::path::{Path, PathBuf};

/// Media types the model takes as an image.
const IMAGE_TYPES: &[&str] = &["image/png", "image/jpeg", "image/gif", "image/webp"];

/// Folder of a node's data directory that holds the files its hub sends
/// ahead of a message, until the message's turn moves them to the
/// agent's workspace.
pub(crate) const HUB_UPLOADS_DIR: &str = "hub-uploads";

/// Where a node keeps the files its hub sends ahead of a message, given
/// its workspaces folder (`<data dir>/workspaces`): beside it, in the
/// data directory, out of every workspace.
pub(crate) fn received_uploads(workspaces: &Path) -> UploadStore {
    let data_dir = workspaces.parent().unwrap_or(workspaces);
    UploadStore::new(data_dir.join(HUB_UPLOADS_DIR))
}

/// What stored attachments give the model, and what the record keeps.
#[derive(Debug, Default)]
pub(crate) struct Stored {
    /// The image blocks, in order
    pub images: Vec<ContentBlock>,
    /// Every attachment written to the workspace
    pub refs: Vec<AttachmentRef>,
}

/// Whether `att` is kept in the workspace rather than inlined.
pub(crate) fn is_stored(att: &MessageAttachment) -> bool {
    att.upload_id.is_some() && (att.type_ == "image" || att.type_ == "file")
}

/// Where an attachment's bytes are when its message arrives.
enum Bytes {
    /// In the message
    Inline(Vec<u8>),
    /// Sent ahead of it, to be found in the received store
    Ahead,
}

/// An attachment checked, ready to write.
struct Decoded {
    reference: AttachmentRef,
    bytes: Bytes,
}

/// Write `attachments` (each [`is_stored`]) to `workspace`, taking the
/// ones sent ahead of the message from `received`.
///
/// # Errors
/// An `attachment_refused` error when one doesn't decode, has no valid
/// upload id or breaks a limit, did not arrive, or can't be written;
/// nothing of the message is given to the model then.
pub(crate) async fn store_all(
    workspace: &Path,
    received: &UploadStore,
    attachments: &[&MessageAttachment],
) -> Result<Stored, ErrorMsg> {
    let decoded = decode_all(attachments)?;
    let mut stored = Stored::default();
    for Decoded { reference, bytes } in decoded {
        let image = match bytes {
            Bytes::Inline(data) => {
                place_in_workspace(workspace, &reference, &data)
                    .await
                    .map_err(|e| not_saved(&reference, &e))?;
                Some(data)
            }
            Bytes::Ahead => {
                let placed = place_received(workspace, received, &reference).await?;
                read_image(&reference, &placed).await?
            }
        };
        if let Some(data) = image.filter(|_| reference.kind == AttachmentKind::Image) {
            stored.images.push(ContentBlock::Image {
                source: ImageSource {
                    source_type: "base64".into(),
                    media_type: reference.media_type.clone(),
                    data: base64::engine::general_purpose::STANDARD.encode(&data),
                },
            });
        }
        stored.refs.push(reference);
    }
    Ok(stored)
}

/// Move the file of `reference` that came ahead of its message from
/// `received` to `workspace`, and let the received copy go. A file
/// already in the workspace at its size was moved by an earlier try of
/// the same message (a turn sent again), and stands.
async fn place_received(
    workspace: &Path,
    received: &UploadStore,
    reference: &AttachmentRef,
) -> Result<PathBuf, ErrorMsg> {
    let Some(source) = received.received(reference) else {
        let placed = workspace.join(reference.workspace_path());
        let there = tokio::fs::symlink_metadata(&placed).await;
        if there.is_ok_and(|meta| meta.is_file() && meta.len() == reference.bytes) {
            return Ok(placed);
        }
        return Err(refused(format!(
            "{} did not arrive on this machine; send the message again",
            reference.name
        )));
    };
    let placed = place_file_in_workspace(workspace, reference, &source)
        .await
        .map_err(|e| not_saved(reference, &e))?;
    // The workspace has it now; the copy that was received is only disk.
    let _ = tokio::fs::remove_file(&source).await;
    if let Some(folder) = source.parent() {
        // Goes only once the message's last file left it.
        let _ = tokio::fs::remove_dir(folder).await;
    }
    Ok(placed)
}

/// The bytes of `reference`'s file at `placed` when it is an image the
/// model is shown: the only attachment read into memory, and bounded by
/// what the model takes.
async fn read_image(reference: &AttachmentRef, placed: &Path) -> Result<Option<Vec<u8>>, ErrorMsg> {
    if reference.kind != AttachmentKind::Image {
        return Ok(None);
    }
    tokio::fs::read(placed)
        .await
        .map(Some)
        .map_err(|e| refused(format!("{} could not be read: {e}", reference.name)))
}

/// Decode `attachments`, sanitize and dedupe their names and check them
/// against the limits.
fn decode_all(attachments: &[&MessageAttachment]) -> Result<Vec<Decoded>, ErrorMsg> {
    let mut decoded = Vec::with_capacity(attachments.len());
    for att in attachments {
        decoded.push(decode(
            att,
            sanitize_file_name(att.name.as_deref().unwrap_or_default()),
        )?);
    }
    dedupe(&mut decoded)?;
    let sizes: Vec<AttachmentSize<'_>> = decoded
        .iter()
        .map(|d| AttachmentSize {
            kind: d.reference.kind,
            name: &d.reference.name,
            bytes: d.reference.bytes,
        })
        .collect();
    check_limits(&sizes).map_err(|e| refused(e.to_string()))?;
    Ok(decoded)
}

/// Make the names of `decoded` unique within each upload. A file sent
/// ahead of the message already has its name, the one it was received
/// under, so it must not need another.
fn dedupe(decoded: &mut [Decoded]) -> Result<(), ErrorMsg> {
    // Forwarded files from different turns already have different directories.
    // Renaming one would break its granted path in the assignment brief.
    let mut directories = std::collections::BTreeMap::new();
    for item in decoded.iter_mut() {
        let ahead = matches!(item.bytes, Bytes::Ahead);
        let r = &mut item.reference;
        directories
            .entry(&r.upload_id)
            .or_insert_with(Vec::new)
            .push((&mut r.name, ahead));
    }
    for names in directories.into_values() {
        let originals: Vec<_> = names.iter().map(|(name, _)| name.to_string()).collect();
        for ((name, ahead), unique) in names.into_iter().zip(dedupe_names(&originals)) {
            if ahead && *name != unique {
                return Err(refused(format!(
                    "{name} was sent twice in one upload; send the message again"
                )));
            }
            *name = unique;
        }
    }
    Ok(())
}

fn decode(att: &MessageAttachment, name: String) -> Result<Decoded, ErrorMsg> {
    let upload_id = att
        .upload_id
        .as_deref()
        .map(UploadId::parse)
        .transpose()
        .map_err(|e| refused(e.to_string()))?
        .ok_or_else(|| refused(format!("{name} has no upload id")))?;
    let (bytes, size) = match att.bytes {
        Some(size) => {
            // What was received is under the name it was sent with.
            if att.name.as_deref() != Some(name.as_str()) {
                return Err(refused(format!("{name} is not the name it was sent under")));
            }
            (Bytes::Ahead, size)
        }
        None => {
            let data = base64::engine::general_purpose::STANDARD
                .decode(att.data.as_bytes())
                .map_err(|e| refused(format!("{name} is not valid base64: {e}")))?;
            let size = data.len() as u64;
            (Bytes::Inline(data), size)
        }
    };
    let kind = if att.type_ == "image" && IMAGE_TYPES.contains(&att.media_type.as_str()) {
        // An image too large for the model is a file, as on the sender.
        image_kind(size)
    } else {
        AttachmentKind::File
    };
    let reference = AttachmentRef {
        upload_id,
        name,
        media_type: att.media_type.clone(),
        kind,
        bytes: size,
        label: att.label.and_then(|l| usize::try_from(l).ok()).unwrap_or(0),
    };
    Ok(Decoded { reference, bytes })
}

fn not_saved(reference: &AttachmentRef, error: &aura_exec_tools::uploads::UploadError) -> ErrorMsg {
    refused(format!("{} could not be saved: {error}", reference.name))
}

fn refused(message: String) -> ErrorMsg {
    ErrorMsg {
        code: "attachment_refused".into(),
        message,
        recoverable: true,
        support_id: None,
    }
}
