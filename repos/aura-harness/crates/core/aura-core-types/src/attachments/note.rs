//! The note a message's text ends with, telling the agent where its
//! attachments are. The local turn, a cloud agent's node and the history
//! rebuilt from the record all write it with [`attachments_note`], so the
//! agent reads the same thing whichever way the message came.

use super::{AttachmentKind, AttachmentRef};
use std::fmt::Write as _;

/// Bytes in a KiB, a MiB and a GiB.
const KIB: u64 = 1024;
const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * 1024 * 1024;

/// The note listing `attachments` and their paths in the workspace; empty
/// when there are none.
///
/// ```text
/// Attached files (in your workspace):
/// - [file 1] report.pdf, 120 KB: .aura/uploads/1764590000000-3fa2c1/report.pdf
/// - [image 1] shot.png, 1.2 MiB: .aura/uploads/1764590000000-3fa2c1/shot.png (shown above)
/// ```
#[must_use]
pub fn attachments_note(attachments: &[AttachmentRef]) -> String {
    if attachments.is_empty() {
        return String::new();
    }
    let mut note = String::from("Attached files (in your workspace):");
    for attachment in attachments {
        note.push_str("\n- ");
        if let Some(chip) = attachment.chip() {
            let _ = write!(note, "{chip} ");
        }
        let _ = write!(
            note,
            "{}, {}: {}",
            attachment.name,
            format_size(attachment.bytes),
            attachment.workspace_path()
        );
        if attachment.kind == AttachmentKind::Image {
            note.push_str(" (shown above)");
        }
    }
    note
}

/// `text` followed by the note on `attachments`, a blank line between.
#[must_use]
pub fn with_attachments_note(text: &str, attachments: &[AttachmentRef]) -> String {
    let note = attachments_note(attachments);
    if note.is_empty() {
        text.to_string()
    } else if text.trim().is_empty() {
        note
    } else {
        format!("{text}\n\n{note}")
    }
}

/// A size for people: `512 B`, `120 KB`, `1.2 MiB`, `10 MiB`, `2.5 GiB`.
#[must_use]
pub fn format_size(bytes: u64) -> String {
    if bytes < KIB {
        return format!("{bytes} B");
    }
    if bytes < MIB {
        return format!("{} KB", bytes.div_ceil(KIB));
    }
    if bytes < GIB {
        return hundredths_of(bytes, MIB, "MiB");
    }
    hundredths_of(bytes, GIB, "GiB")
}

/// `bytes` in `unit`s to two decimals, trailing zeros dropped.
fn hundredths_of(bytes: u64, unit: u64, name: &str) -> String {
    // Hundredths of the unit, rounded, without going through floats.
    let hundredths = (u128::from(bytes) * 100 + u128::from(unit) / 2) / u128::from(unit);
    let whole = hundredths / 100;
    let fraction = hundredths % 100;
    match fraction {
        0 => format!("{whole} {name}"),
        f if f % 10 == 0 => format!("{whole}.{} {name}", f / 10),
        f => format!("{whole}.{f:02} {name}"),
    }
}
