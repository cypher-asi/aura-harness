//! A turn's attached files, brought to its node before its prompt
//! ([`CloudHub::deliver_uploads`]).
//!
//! Files a user attaches have no size limit (the user's decision; see
//! `aura_core_types::attachments`). A turn's prompt travels in one
//! WebSocket frame, which has one, so a file's bytes no longer ride in
//! it: each file is sent ahead in parts
//! ([`NodeClient::send_upload`]) and the prompt names it with its size
//! and no data ([`MessageAttachment::bytes`]). The hub reads one part at
//! a time, so a file of any size costs it no memory.
//!
//! # Invariants
//!
//! * The prompt goes only once every file arrived: a file that could not
//!   be sent fails the turn before it starts, saying which and why.
//! * A node that takes no parts (one from before them, or one reached
//!   over boxd's exec API) gets the files inside the prompt, as before,
//!   when they fit a frame together ([`INLINE_BYTES`]); when they don't,
//!   the turn fails saying its machine runs an older Aura, and the hub
//!   updates the node at once, as it does after every turn. So that is a
//!   node between two builds, not a limit on files.

use aura_core_protocol::cloud::UPLOAD_PARTS;
use aura_core_protocol::MessageAttachment;
use aura_core_types::attachments::AttachmentRef;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::super::node_client::NodeClient;
use super::super::{CloudHub, TurnAsk, TurnUpload};
use super::RemoteEvent;

/// Most bytes of a turn's files sent inside its prompt to a node that
/// takes no parts: 10 MiB is about 13.4 MiB once base64-encoded, under
/// the 16 MiB frame such a node takes. Not a limit on files.
const INLINE_BYTES: u64 = 10 * 1024 * 1024;

/// What the turn fails with when it was stopped while its files went.
const STOPPED: &str = "it was stopped while its files were sent";

impl CloudHub {
    /// After a turn of `hex` that never started because its files could
    /// not be sent: nothing the hub started runs there, so a node from
    /// before files in parts is brought up to the hub's build now.
    pub(in crate::hub) async fn update_unstarted(&self, hex: &str) {
        self.update_after_turn(hex).await;
    }

    /// Bring `node` the files `ask` carries and name them in its prompt.
    /// Returns whether the turn may go on: when a file could not be
    /// sent, the turn's failure went out on `tx` and it must not start.
    pub(in crate::hub) async fn deliver_uploads(
        &self,
        node: &NodeClient,
        hex: &str,
        ask: &mut TurnAsk,
        tx: &mpsc::Sender<RemoteEvent>,
        cancel: &CancellationToken,
    ) -> bool {
        let uploads = std::mem::take(&mut ask.uploads);
        if uploads.is_empty() {
            return true;
        }
        let in_parts = node.takes_files() && self.fleet.node_has(hex, UPLOAD_PARTS);
        let sent = if in_parts {
            tokio::select! {
                biased;
                () = cancel.cancelled() => Err(STOPPED.to_string()),
                sent = send_in_parts(node, &uploads, tx) => sent,
            }
        } else {
            inline(&uploads).await
        };
        match sent {
            Ok(attachments) => {
                tracing::info!(agent = %hex, files = attachments.len(), in_parts, "Sent the turn's files to its node");
                ask.attachments.extend(attachments);
                true
            }
            Err(why) => {
                tracing::warn!(agent = %hex, error = %why, "Could not send the turn's files");
                let _ = tx.send(RemoteEvent::Failed(why)).await;
                false
            }
        }
    }
}

/// Send each of `uploads` to `node` in parts, showing how far along it
/// is on `tx`, and name them for the prompt.
async fn send_in_parts(
    node: &NodeClient,
    uploads: &[TurnUpload],
    tx: &mpsc::Sender<RemoteEvent>,
) -> Result<Vec<MessageAttachment>, String> {
    let mut attachments = Vec::with_capacity(uploads.len());
    for upload in uploads {
        let reference = &upload.reference;
        let mut shown = None;
        let progress = |sent: u64| {
            let tenth = tenths(sent, reference.bytes);
            if shown.replace(tenth) != Some(tenth) {
                let status = format!("Sending {} to its machine: {}%", reference.name, tenth * 10);
                // A status that finds the stream full is only skipped.
                let _ = tx.try_send(RemoteEvent::Status(status));
            }
        };
        node.send_upload(reference, &upload.path, progress)
            .await
            .map_err(|err| format!("Attachment {} was not sent: {err}", reference.name))?;
        attachments.push(wire(reference, String::new(), Some(reference.bytes)));
    }
    Ok(attachments)
}

/// How many tenths of `whole` `sent` is, 0 to 10.
fn tenths(sent: u64, whole: u64) -> u64 {
    if whole == 0 {
        return 10;
    }
    (u128::from(sent.min(whole)) * 10 / u128::from(whole))
        .try_into()
        .unwrap_or(10)
}

/// `uploads` with their bytes, for a node that takes them only inside
/// the prompt.
async fn inline(uploads: &[TurnUpload]) -> Result<Vec<MessageAttachment>, String> {
    let total = uploads.iter().fold(0_u64, |sum, upload| {
        sum.saturating_add(upload.reference.bytes)
    });
    if total > INLINE_BYTES {
        return Err(
            "Its machine runs an older Aura that can't take files this large. It is brought up \
             to date while it is idle: send the message again in a minute."
                .to_string(),
        );
    }
    let mut attachments = Vec::with_capacity(uploads.len());
    for upload in uploads {
        let reference = &upload.reference;
        let not_sent = |why: String| format!("Attachment {} was not sent: {why}", reference.name);
        let data = tokio::fs::read(&upload.path)
            .await
            .map_err(|err| not_sent(err.to_string()))?;
        if data.len() as u64 != reference.bytes {
            return Err(not_sent("it changed after it was attached".to_string()));
        }
        let data = aura_exec_tools::assets::encode(&data);
        attachments.push(wire(reference, data, None));
    }
    Ok(attachments)
}

/// `reference` as a node takes it in a prompt: with its `data`, or with
/// the `bytes` of the file sent ahead.
fn wire(reference: &AttachmentRef, data: String, bytes: Option<u64>) -> MessageAttachment {
    MessageAttachment {
        type_: reference.kind.word().to_string(),
        media_type: reference.media_type.clone(),
        data,
        name: Some(reference.name.clone()),
        source_url: None,
        upload_id: Some(reference.upload_id.to_string()),
        label: u32::try_from(reference.label).ok().filter(|l| *l > 0),
        bytes,
    }
}
