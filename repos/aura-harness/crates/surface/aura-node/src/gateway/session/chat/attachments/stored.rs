//! Attachments sent with an `upload_id`: kept in the agent's workspace at
//! `.aura/uploads/<upload id>/<name>`, the images also given to the
//! model, and listed in a note at the end of the text.
//!
//! Everything the sender says is checked again here: each name is
//! sanitized and made unique, the upload id must be one, and the
//! message's attachments must pass the limits as a whole, else the
//! message is refused.

use crate::protocol::{ErrorMsg, MessageAttachment};
use aura_core_types::attachments::{
    check_limits, dedupe_names, sanitize_file_name, AttachmentKind, AttachmentRef, AttachmentSize,
    UploadId,
};
use aura_exec_tools::uploads::place_in_workspace;
use aura_model::{ContentBlock, ImageSource};
use base64::Engine;
use std::path::Path;

/// Media types the model takes as an image.
const IMAGE_TYPES: &[&str] = &["image/png", "image/jpeg", "image/gif", "image/webp"];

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

/// An attachment decoded and checked, ready to write.
struct Decoded {
    reference: AttachmentRef,
    data: Vec<u8>,
}

/// Write `attachments` (each [`is_stored`]) to `workspace`.
///
/// # Errors
/// An `attachment_refused` error when one doesn't decode, has no valid
/// upload id or breaks a limit, or can't be written; nothing of the
/// message is given to the model then.
pub(crate) async fn store_all(
    workspace: &Path,
    attachments: &[&MessageAttachment],
) -> Result<Stored, ErrorMsg> {
    let decoded = decode_all(attachments)?;
    let mut stored = Stored::default();
    for Decoded { reference, data } in decoded {
        place_in_workspace(workspace, &reference, &data)
            .await
            .map_err(|e| refused(format!("{} could not be saved: {e}", reference.name)))?;
        if reference.kind == AttachmentKind::Image {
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
    // Forwarded files from different turns already have different directories.
    // Renaming one would break its granted path in the assignment brief.
    let mut directories = std::collections::BTreeMap::new();
    for item in &mut decoded {
        let r = &mut item.reference;
        directories
            .entry(&r.upload_id)
            .or_insert_with(Vec::new)
            .push(&mut r.name);
    }
    for names in directories.into_values() {
        let originals: Vec<_> = names.iter().map(|name| name.to_string()).collect();
        for (name, unique) in names.into_iter().zip(dedupe_names(&originals)) {
            *name = unique;
        }
    }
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

fn decode(att: &MessageAttachment, name: String) -> Result<Decoded, ErrorMsg> {
    let upload_id = att
        .upload_id
        .as_deref()
        .map(UploadId::parse)
        .transpose()
        .map_err(|e| refused(e.to_string()))?
        .ok_or_else(|| refused(format!("{name} has no upload id")))?;
    let data = base64::engine::general_purpose::STANDARD
        .decode(att.data.as_bytes())
        .map_err(|e| refused(format!("{name} is not valid base64: {e}")))?;
    let kind = if att.type_ == "image" && IMAGE_TYPES.contains(&att.media_type.as_str()) {
        AttachmentKind::Image
    } else {
        AttachmentKind::File
    };
    let reference = AttachmentRef {
        upload_id,
        name,
        media_type: att.media_type.clone(),
        kind,
        bytes: data.len() as u64,
        label: att.label.and_then(|l| usize::try_from(l).ok()).unwrap_or(0),
    };
    Ok(Decoded { reference, data })
}

fn refused(message: String) -> ErrorMsg {
    ErrorMsg {
        code: "attachment_refused".into(),
        message,
        recoverable: true,
        support_id: None,
    }
}
