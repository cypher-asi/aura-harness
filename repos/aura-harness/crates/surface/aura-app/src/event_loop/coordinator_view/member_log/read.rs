//! Where [`super::MemberLogTool`] reads here: a member's record, and this
//! app's log. Both reads block, so they run off the async runtime.

use crate::event_loop::subagents::AgentHub;
use crate::record_loader::{format_local_time, scan_tail, summarize_record, tx_type_label};
use aura_core_types::{AgentId, RecordEntry, TransactionType};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;
use std::sync::Arc;

/// Record entries read to find a member's recent turns.
const SCANNED: usize = 600;
/// Bytes read from the end of this app's log.
pub(super) const APP_LOG_BYTES: u64 = 2 * 1024 * 1024;
/// Most characters kept of one line of this app's log.
const LINE_CHARS: usize = 300;
/// How many hex digits of an agent id a log line shows.
const ID_DIGITS: usize = 16;

/// Turn `turn` (1 the latest) of `member`'s record ([`turn_text`]).
pub(super) async fn turns(
    hub: &Arc<AgentHub>,
    member: AgentId,
    turn: usize,
) -> Result<String, String> {
    let hub = Arc::clone(hub);
    let read =
        tokio::task::spawn_blocking(move || scan_tail(hub.factory.store.as_ref(), member, SCANNED))
            .await;
    let entries = match read {
        Ok(Ok(entries)) => entries,
        Ok(Err(e)) => return Err(format!("its record couldn't be read: {e}")),
        Err(e) => return Err(format!("its record couldn't be read: {e}")),
    };
    turn_text(&entries, turn.clamp(1, super::MAX_TURN))
        .ok_or_else(|| format!("its record holds no turn {turn} back"))
}

/// Turn `turn` (1 the latest) of `entries`, oldest first: a line saying
/// which, then one line per entry, as `14:02:11 ToolCall run_command
/// cargo test`. A turn starts at a prompt. `None` when `entries` hold no
/// turn that far back.
pub(super) fn turn_text(entries: &[RecordEntry], turn: usize) -> Option<String> {
    let starts: Vec<usize> = (entries.iter().enumerate())
        .filter(|(_, entry)| entry.tx.tx_type == TransactionType::UserPrompt)
        .map(|(at, _)| at)
        .collect();
    // The latest turn may have started before the entries read.
    let (from, began) = match starts.len().checked_sub(turn) {
        Some(at) => (starts[at], ""),
        None if turn == 1 && !entries.is_empty() => (0, ", started before what was read"),
        None => return None,
    };
    let to = (starts.iter().copied())
        .find(|start| *start > from)
        .unwrap_or(entries.len());
    let (first, last) = (entries.get(from)?, entries.get(to.checked_sub(1)?)?);
    let mut text = format!(
        "Turn {turn} of {} read{began}: {} to {}, {} entries",
        starts.len().max(1),
        format_local_time(first.tx.ts_ms),
        format_local_time(last.tx.ts_ms),
        to - from,
    );
    for line in entries[from..to].iter().filter_map(line_of) {
        text.push('\n');
        text.push_str(&line);
    }
    Some(text)
}

/// `entry` as a line, unless it says nothing of trouble: a model's
/// thinking, or a tool call the policy allowed.
fn line_of(entry: &RecordEntry) -> Option<String> {
    let tx = &entry.tx;
    if tx.tx_type == TransactionType::Reasoning {
        return None;
    }
    let summary = summarize_record(tx);
    if tx.tx_type == TransactionType::PolicyDecision && summary.contains(" · allow · ") {
        return None;
    }
    let (label, _) = tx_type_label(tx.tx_type);
    Some(format!("{} {label} {summary}", format_local_time(tx.ts_ms)))
}

/// The lines of this app's log about `member`, whose code is `code`
/// ([`app_lines`]).
pub(super) async fn app(member: AgentId, code: &str) -> Result<String, String> {
    let home = aura_config::AuraHome::resolve()
        .map_err(|e| format!("this app's home couldn't be found: {e}"))?;
    let path = aura_config::app_log_path(&home.path);
    let read = tokio::task::spawn_blocking(move || tail_of(&path, APP_LOG_BYTES)).await;
    let log = match read {
        Ok(Ok(log)) => log,
        Ok(Err(e)) => return Err(format!("this app's log couldn't be read: {e}")),
        Err(e) => return Err(format!("this app's log couldn't be read: {e}")),
    };
    let id = member.to_hex();
    Ok(app_lines(&log, &id[..ID_DIGITS], code))
}

/// The last `bytes` of the file at `path`, from a line's start.
pub(super) fn tail_of(path: &Path, bytes: u64) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let from = file.metadata()?.len().saturating_sub(bytes);
    file.seek(SeekFrom::Start(from))?;
    let mut raw = Vec::new();
    file.take(bytes).read_to_end(&mut raw)?;
    let text = String::from_utf8_lossy(&raw).into_owned();
    if from == 0 {
        return Ok(text);
    }
    // A read from the middle of the file starts mid-line.
    Ok(text
        .split_once('\n')
        .map_or_else(String::new, |(_, rest)| rest.to_string()))
}

/// The lines of `log` that name the agent whose id starts with `id`, or
/// its code `code` as a word, each cut to [`LINE_CHARS`], after a line
/// counting them.
pub(super) fn app_lines(log: &str, id: &str, code: &str) -> String {
    let lines: Vec<String> = (log.lines())
        .filter(|line| line.contains(id) || names(line, code))
        .map(|line| line.chars().take(LINE_CHARS).collect())
        .collect();
    if lines.is_empty() {
        return format!("No lines about {code} in the end of this app's log.");
    }
    format!(
        "{} lines about {code} in this app's log, newest last:\n{}",
        lines.len(),
        lines.join("\n")
    )
}

/// Whether `line` has `code` as a word of its own.
fn names(line: &str, code: &str) -> bool {
    !code.is_empty()
        && line.match_indices(code).any(|(at, _)| {
            let before = line[..at].chars().next_back();
            let after = line[at + code.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
}
