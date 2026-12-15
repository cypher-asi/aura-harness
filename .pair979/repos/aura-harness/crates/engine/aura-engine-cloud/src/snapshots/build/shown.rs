//! How a snapshot build's steps read on its boot's waiting lines.

use crate::boot::human_bytes;

/// Longest command shown on a waiting line, in characters.
const MAX_WAIT_COMMAND_CHARS: usize = 80;

/// An upload's waiting line: `uploading /tmp/aura (40 MiB of 140 MiB) to b1`.
#[must_use]
pub fn uploading(path: &str, sent: u64, total: u64, machine: &str) -> String {
    if sent >= total {
        return format!(
            "uploading {path} ({}) to {machine}: sent, waiting for boxd to write it",
            human_bytes(total)
        );
    }
    format!(
        "uploading {path} ({} of {}) to {machine}",
        human_bytes(sent),
        human_bytes(total)
    )
}

/// What a build step waits on, as shown: the image's first boot by name
/// (its output goes nowhere, so this line is all a boot shows of it),
/// any other command cut short.
pub(in crate::snapshots) fn step_waits_on(command: &str, builder: &str) -> String {
    if command.contains("cloud-init status --wait") {
        return format!("waiting for {builder}'s first boot (cloud-init)");
    }
    format!("{} on {builder}", shown_command(command))
}

/// `command` as a waiting line shows it: on one line, cut short, quoted.
pub(in crate::snapshots) fn shown_command(command: &str) -> String {
    let one_line = command.split_whitespace().collect::<Vec<_>>().join(" ");
    let shown = if one_line.chars().count() > MAX_WAIT_COMMAND_CHARS {
        let mut cut: String = one_line.chars().take(MAX_WAIT_COMMAND_CHARS - 1).collect();
        cut.push('…');
        cut
    } else {
        one_line
    };
    format!("`{shown}`")
}
