//! Recipient-scoped grants. Only trusted turn delivery writes these records, outside
//! checkouts. Never open a path supplied by a tool or use its metadata as a Blob key.
use super::{store, AgentHub, AgentId, AttachmentRef, UploadStore};
use aura_core_types::attachments::{
    check_limits, AttachmentSize, UploadId, MAX_ATTACHMENTS, UPLOADS_DIR,
};
use serde_json::Value;
use std::path::{Path, PathBuf};
use tokio::fs;

fn owner(store: &UploadStore, agent: AgentId) -> PathBuf {
    store.root().join(".grants").join(agent.to_hex())
}

/// Record the subset of a trusted prompt's refs placed for this agent.
pub(crate) async fn authorize_delivery(
    store: &UploadStore,
    agent: AgentId,
    refs: &[AttachmentRef],
) -> Result<(), String> {
    for r in refs {
        let dir = owner(store, agent).join(r.upload_id.as_str());
        fs::create_dir_all(&dir).await.map_err(|e| io_error(&e))?;
        let key = blake3::hash(r.name.as_bytes()).to_hex();
        let data = serde_json::to_vec(r).map_err(|e| e.to_string())?;
        let tmp = dir.join(format!(".{}", uuid::Uuid::new_v4()));
        fs::write(&tmp, data).await.map_err(|e| io_error(&e))?;
        fs::rename(&tmp, dir.join(key.as_str()))
            .await
            .map_err(|e| io_error(&e))?;
    }
    Ok(())
}
fn io_error(e: &std::io::Error) -> String {
    format!("Cannot save attachment access: {e}; resend the attachment.")
}

const DENIED: &str =
    "Attachment unavailable to this sender. Ask the original sender to reattach and resend it.";

/// Match one reference in an explicit field or in prose. Read only the small
/// grant set for this sender and this upload (one message, at most ten files).
async fn lookup(root: &Path, tail: &str, exact: bool) -> Result<AttachmentRef, String> {
    let (id, name) = tail.split_once('/').ok_or(DENIED)?;
    let id = UploadId::parse(id).map_err(|_| DENIED)?;
    let mut entries = fs::read_dir(root.join(id.as_str()))
        .await
        .map_err(|_| DENIED)?;
    let mut best: Option<AttachmentRef> = None;
    while let Some(entry) = entries.next_entry().await.map_err(|_| DENIED)? {
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let bytes = fs::read(entry.path()).await.map_err(|_| DENIED)?;
        let r: AttachmentRef = serde_json::from_slice(&bytes).map_err(|_| DENIED)?;
        if let Some(after) = name.strip_prefix(&r.name) {
            let end = after.is_empty() || (!exact && prose_boundary(after));
            if end && r.upload_id == id && best.as_ref().is_none_or(|b| b.name.len() < r.name.len())
            {
                best = Some(r);
            }
        }
    }
    best.ok_or_else(|| DENIED.into())
}

// A period may finish a sentence; it must not truncate an extension.
fn prose_boundary(after: &str) -> bool {
    after.starts_with(char::is_whitespace)
        || after.starts_with(['`', '\'', '"'])
        || after
            .trim_start_matches(['.', ',', ';', ':', '!', '?', ')', ']'])
            .is_empty()
        || after
            .trim_start_matches(['.', ',', ';', ':', '!', '?', ')', ']'])
            .starts_with(char::is_whitespace)
}

/// Resolve explicit workspace-path selectors against sender grants before
/// touching the global store. Legacy refs with proven ownership are promoted
/// on send; an unknown reference is never promoted merely because it exists.
pub(crate) async fn forwarded(
    hub: &AgentHub,
    sender: AgentId,
    text: &str,
    attachments: Option<&Value>,
) -> Result<Vec<AttachmentRef>, String> {
    if !text.contains(".aura/uploads/") && attachments.is_none_or(Value::is_null) {
        return Ok(Vec::new());
    }
    let store = store(hub);
    let refs = select(&store, sender, text, attachments).await?;
    for r in &refs {
        store
            .ensure_durable(r)
            .await
            .map_err(|e| format!("Could not forward {}: {e}; retry or reattach.", r.name))?;
    }
    Ok(refs)
}

async fn select(
    store: &UploadStore,
    sender: AgentId,
    text: &str,
    attachments: Option<&Value>,
) -> Result<Vec<AttachmentRef>, String> {
    let prefix = format!("{UPLOADS_DIR}/");
    let root = owner(store, sender);
    let mut paths = Vec::new();
    if let Some(v) = attachments.filter(|v| !v.is_null()) {
        for path in v
            .as_array()
            .ok_or("attachments must be an array of workspace paths")?
        {
            let tail = path
                .as_str()
                .and_then(|s| s.strip_prefix(&prefix))
                .ok_or(DENIED)?;
            paths.push((tail, true));
        }
    }
    for (i, _) in text.match_indices(&prefix) {
        paths.push((&text[i + prefix.len()..], false));
    }
    let mut refs = Vec::new();
    for (tail, exact) in paths {
        let reference = lookup(&root, tail, exact).await?;
        if !refs.contains(&reference) {
            refs.push(reference);
        }
        if refs.len() > MAX_ATTACHMENTS {
            return Err("Too many attachments to forward".into());
        }
    }
    let sizes = refs
        .iter()
        .map(|r| AttachmentSize {
            kind: r.kind,
            name: &r.name,
            bytes: r.bytes,
        })
        .collect::<Vec<_>>();
    check_limits(&sizes).map_err(|e| e.to_string())?;
    Ok(refs)
}

#[cfg(test)]
mod tests;
