use aura_core_types::attachments::{check_limits, sanitize_file_name, AttachmentSize};
use aura_ui::events::{Attachment, AttachmentKind};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upload {
    pub name: String,
    pub media_type: String,
    data: String,
}
impl std::fmt::Debug for Upload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Upload")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}
impl Upload {
    pub fn new(name: &str, media_type: &str, data: &[u8]) -> Self {
        Self {
            name: sanitize_file_name(name),
            media_type: media_type.into(),
            data: STANDARD.encode(data),
        }
    }
}
pub fn attachments(files: &[Upload]) -> anyhow::Result<Vec<Attachment>> {
    let mut items = Vec::new();
    for (i, file) in files.iter().enumerate() {
        let data = STANDARD.decode(&file.data)?;
        let kind = if matches!(
            file.media_type.as_str(),
            "image/png" | "image/jpeg" | "image/webp" | "image/gif"
        ) {
            AttachmentKind::Image
        } else {
            AttachmentKind::File
        };
        items.push(Attachment {
            kind,
            name: sanitize_file_name(&file.name),
            media_type: file.media_type.clone(),
            data: data.into(),
            label: i + 1,
        });
    }
    check_limits(
        &items
            .iter()
            .map(|a| AttachmentSize {
                kind: a.kind,
                name: &a.name,
                bytes: a.bytes() as u64,
            })
            .collect::<Vec<_>>(),
    )?;
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wire_round_trip_preserves_bytes_and_enforces_desktop_limits() {
        let file = Upload::new("../sample.png", "image/png", &[1, 2, 3, 4]);
        let wire = serde_json::to_vec(&vec![file.clone()]).unwrap();
        let decoded: Vec<Upload> = serde_json::from_slice(&wire).unwrap();
        let stored = attachments(&decoded).unwrap();
        assert_eq!(stored[0].data.as_ref(), &[1, 2, 3, 4]);
        assert_eq!(stored[0].chip(), "[image 1]");
        assert!(!stored[0].name.contains('/'));
        assert!(attachments(&vec![file; 6]).is_err());
    }
}
