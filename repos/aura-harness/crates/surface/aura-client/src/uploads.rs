use aura_core_types::attachments::{check_limits, sanitize_file_name, AttachmentSize};
use aura_ui::events::{Attachment, AttachmentKind};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upload {
    pub name: String,
    pub media_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<usize>,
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
            label: None,
            data: STANDARD.encode(data),
        }
    }
}
impl Upload {
    fn kind(&self) -> AttachmentKind {
        if matches!(
            self.media_type.as_str(),
            "image/png" | "image/jpeg" | "image/webp" | "image/gif"
        ) {
            AttachmentKind::Image
        } else {
            AttachmentKind::File
        }
    }
    pub fn chip(&self) -> Option<String> {
        self.label.map(|label| self.kind().chip(label))
    }
    pub fn label_after(&mut self, files: &[Self]) -> anyhow::Result<String> {
        let kind = self.kind();
        let previous = files
            .iter()
            .enumerate()
            .filter(|(_, f)| f.kind() == kind)
            .map(|(i, f)| f.label.unwrap_or(i + 1))
            .max()
            .unwrap_or(0);
        let label = previous
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("Attachment label is too large"))?;
        self.label = Some(label);
        Ok(kind.chip(label))
    }
}

/// An edit inside a live chip acts on the whole attachment. A selection that
/// spans ordinary text is already represented by the native control's value.
pub fn edit_chips(previous: &str, next: String, files: &[Upload]) -> String {
    if files.is_empty() || previous == next {
        return next;
    }
    let start = previous
        .chars()
        .zip(next.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let suffix = previous[start..]
        .chars()
        .rev()
        .zip(next[start..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let end = previous.len() - suffix;
    let inserted = &next[start..next.len() - suffix];
    for chip in files.iter().filter_map(Upload::chip) {
        for (left, _) in previous.match_indices(&chip) {
            let right = left + chip.len();
            if start < left || end > right || start >= right || end <= left {
                continue;
            }
            if start == end {
                return format!("{}{inserted}{}", &previous[..right], &previous[right..]);
            }
            return format!("{}{inserted}{}", &previous[..left], &previous[right..]);
        }
    }
    next
}

pub fn attachments(files: &[Upload]) -> anyhow::Result<Vec<Attachment>> {
    let mut items = Vec::new();
    let mut labels = std::collections::BTreeSet::new();
    for (i, file) in files.iter().enumerate() {
        let data = STANDARD.decode(&file.data)?;
        let kind = file.kind();
        let label = file.label.unwrap_or(i + 1);
        anyhow::ensure!(
            label > 0 && labels.insert(kind.chip(label)),
            "Duplicate or empty attachment label"
        );
        items.push(Attachment {
            kind,
            name: sanitize_file_name(&file.name),
            media_type: file.media_type.clone(),
            data: data.into(),
            label,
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
