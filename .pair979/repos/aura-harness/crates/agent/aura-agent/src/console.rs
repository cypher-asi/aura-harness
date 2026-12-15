//! Visual block helpers for the structured console transcript.
//!
//! These helpers render the task → turn → sampling topology and the
//! per-iteration tool-execution batches as multi-line "blocks" with
//! light box-drawing rules so an operator can scan a single log file
//! and immediately see where one sampling request ends and the next
//! begins.
//!
//! Every block is emitted through `tracing::info!` with a dedicated
//! `"aura::console"` target so the custom event formatter in
//! `crates/surface/aura-node/src/console_format.rs` can render the
//! message verbatim — without level / target / field noise — while
//! every other log line keeps the default compact format.
//!
//! ## Layout
//!
//! Standard rows use [`wrap_row`], which renders
//! `│   <label padded to 14> <value>` and pre-wraps long values so
//! that continuation lines start at column 19 (directly under the
//! value column) instead of letting the terminal soft-wrap them back
//! to column 0. The wrap is gated on TTY detection — when stdout is
//! not a terminal (e.g. piped to a file) the helper falls back to a
//! single-line render so log files stay byte-identical to the pre-
//! wrap layout. The row / value helpers are shared with the model and
//! inbound transcripts via [`aura_model::console::layout`].
//!
//! ## Colors
//!
//! Borders / labels / header lines are styled with [`colored`].
//! `colored` auto-disables when stdout is not a TTY and honors the
//! `NO_COLOR` env var, so colorization is opt-out for free on
//! redirected output. Value tokens are deliberately *not* colored
//! inline — that would inject ANSI escape bytes into the value
//! string and confuse [`wrap_row`]'s column math.

use std::time::Duration;

use aura_model::console::layout::{
    collapse_for_row, destination_tag, human_bytes, human_duration_ms, wrap_row,
};
use aura_model::StreamPhase;
use colored::Colorize;
use tracing::info;

use crate::types::{ToolCallInfo, ToolCallResult};

/// Tracing target the custom formatter recognises and renders verbatim.
pub use aura_model::console::CONSOLE_TARGET;

/// Render `─── task <8> turn N sampling I ───` as a separator at the
/// top of every sampling request. Emitted by
/// [`crate::agent_loop::sampling::run_sampling_request`].
pub fn sampling_boundary(task_id: &str, turn: u32, iter: usize) {
    let short = short_task_id(task_id);
    let line =
        format!("─── task {short} · turn {turn} · sampling {iter} ──────────────────────────────");
    info!(target: CONSOLE_TARGET, "{}", line.bright_cyan());
}

/// Render the "tools requested + executed" block from a tool-use
/// stop reason. Each tool gets one line with a status glyph
/// (`✓` success, `✗` error, `↺` cached) so the operator can spot
/// failed calls without scanning fields.
pub fn tools_block(
    calls: &[ToolCallInfo],
    results: &[ToolCallResult],
    cached_ids: &std::collections::HashSet<String>,
    blocked_ids: &std::collections::HashSet<String>,
) {
    let executed = calls.len() - cached_ids.len();
    let mut out = String::new();
    let header = format!(
        "tools  ({} requested · {} cached · {} to execute)",
        calls.len(),
        cached_ids.len(),
        executed,
    );
    out.push_str(&format!("{} {}\n", "┌─".dimmed(), header.blue().bold(),));

    for call in calls {
        let result = results.iter().find(|r| r.tool_use_id == call.id);
        let (glyph, glyph_color): (char, colored::Color) = match result {
            None => ('·', colored::Color::BrightBlack),
            Some(r) if r.is_error => ('✗', colored::Color::Red),
            Some(_) if cached_ids.contains(&call.id) => ('↺', colored::Color::Yellow),
            Some(_) if blocked_ids.contains(&call.id) => ('⊘', colored::Color::Yellow),
            Some(_) => ('✓', colored::Color::Green),
        };
        let short_id = short_tool_use_id(&call.id);
        let len_str = result.map_or_else(String::new, |r| human_bytes(r.content.len()));
        let error_note = result
            .filter(|r| r.is_error)
            .map(|r| format!("  {}", collapse_for_row(&r.content, 140).red()))
            .unwrap_or_default();
        out.push_str(&format!(
            "{}   {} {name:<14} [{short_id}]  {len:>8}{error_note}\n",
            "│".dimmed(),
            glyph.to_string().color(glyph_color),
            name = call.name,
            len = len_str,
        ));
        if let Some(summary) = tool_arg_summary(&call.name, &call.input) {
            out.push_str(&format!(
                "{}      {}\n",
                "│".dimmed(),
                collapse_for_row(&summary, 160).bright_black(),
            ));
        }
    }
    out.push_str(&format!("{}", "└─".dimmed()));
    info!(target: CONSOLE_TARGET, "{out}");
}

/// Human-readable label for a [`StreamPhase`] used in the live
/// transcript trail.
fn stream_phase_label(phase: StreamPhase) -> &'static str {
    match phase {
        StreamPhase::Connecting => "stream open",
        StreamPhase::Thinking => "thinking",
        StreamPhase::Text => "writing",
        StreamPhase::ToolInput => "tool_input",
        StreamPhase::Ping => "ping",
    }
}

/// Emit a single continuation line marking a streaming phase
/// transition (e.g. the model entering its extended-thinking block),
/// stamped with the elapsed time since the request opened.
///
/// Rendered between the request block and the eventual response /
/// tools block so a long, otherwise-silent turn shows a live trail of
/// what the model is doing — and the `t+` clock makes a creeping
/// stall visible before the per-event liveness timeout fires.
pub fn stream_phase_line(phase: StreamPhase, elapsed: Duration) {
    let elapsed_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    let body = format!(
        "{}   {} {:<12} (t+{})",
        "│".dimmed(),
        "⋯".bright_black(),
        stream_phase_label(phase),
        human_duration_ms(elapsed_ms),
    );
    info!(target: CONSOLE_TARGET, "{body}");
}

/// Inputs to [`stream_timeout_block`]. Captures the state of the
/// stalled stream at the moment the per-event liveness timeout fired.
pub struct StreamTimeoutView<'a> {
    /// Silence allowed before the timeout fired, in milliseconds.
    pub elapsed_ms: u64,
    /// Last streaming phase observed before the stall, if any frame
    /// arrived at all (`None` => the stream stalled before the first
    /// liveness frame, i.e. a slow time-to-first-byte).
    pub last_phase: Option<StreamPhase>,
    /// The tool whose input was streaming when the stream went quiet.
    pub open_tool: Option<&'a str>,
    /// Bytes of thinking content accumulated before the stall.
    pub thinking_bytes: usize,
    /// Bytes of assistant text accumulated before the stall.
    pub text_bytes: usize,
}

/// Render a dedicated failure block when the streaming pump's
/// per-event liveness timeout fires. Symmetric to
/// [`aura_model::console::anthropic_response_block`] but red — turns the previously-silent
/// 90s gap into an actionable box naming the stalled phase and how
/// much content had streamed before the stream went quiet.
pub fn stream_timeout_block(view: &StreamTimeoutView<'_>) {
    let mut out = String::new();
    let header = "← stream_event_timeout".red().bold();
    let tag = destination_tag("aura-network", None);
    out.push_str(&format!("{} {header}  {tag}\n", "┌─".dimmed()));
    out.push_str(&wrap_row(
        "class",
        &format!(
            "{:<22} elapsed {:>7}",
            "stream_event_timeout",
            human_duration_ms(view.elapsed_ms)
        ),
    ));
    let phase_label = view
        .last_phase
        .map_or("none (no content yet)", stream_phase_label);
    out.push_str(&wrap_row(
        "stalled",
        &format!(
            "last phase={phase_label} · {} thinking / {} text",
            human_bytes(view.thinking_bytes),
            human_bytes(view.text_bytes),
        ),
    ));
    if let Some(tool) = view.open_tool {
        out.push_str(&wrap_row(
            "open tool",
            &format!("{tool} (input still streaming)"),
        ));
    }
    out.push_str(&format!("{}", "└─".dimmed()));
    info!(target: CONSOLE_TARGET, "{out}");
}

/// Banner emitted at the top of a freshly-minted task. Replaces the
/// pre-block `"Starting agent task"` info log; spans carry the rest.
pub fn task_start_banner(task_id: &str, max_turns: u32, max_iterations_per_task: u32) {
    let short = short_task_id(task_id);
    let line = format!(
        "═══ task {short} started · max_turns {max_turns} · max_iterations {max_iterations_per_task} ═══"
    );
    info!(target: CONSOLE_TARGET, "{}", line.bright_green().bold());
}

// ----------------------------------------------------------------------
// Formatting primitives
// ----------------------------------------------------------------------

/// Render the first 8 hex chars of a task UUID (the prefix is
/// universally enough to disambiguate concurrent tasks in a single
/// log file). Accepts any string; if it's too short, the original
/// is returned unchanged.
fn short_task_id(task_id: &str) -> &str {
    task_id.get(..8).unwrap_or(task_id)
}

/// Render `toolu_…AbCd` from `toolu_01PEmY2JQVEmZh8FErm4R56d`. Keeps
/// the recognizable Anthropic prefix and the last 4 chars so two
/// concurrent calls in the same batch don't collide visually.
fn short_tool_use_id(id: &str) -> String {
    if id.len() <= 12 {
        return id.to_string();
    }
    let last4: String = id
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let prefix = id.get(..6).unwrap_or(id);
    format!("{prefix}…{last4}")
}

/// Extract the primary argument for a tool call so the console can
/// show *what* a call operated on (the command, path, pattern, …) on
/// its own line beneath the tool name. Returns `None` for tools with
/// no single meaningful scalar argument.
fn tool_arg_summary(name: &str, input: &serde_json::Value) -> Option<String> {
    let str_field = |key: &str| input.get(key).and_then(|v| v.as_str()).map(str::to_string);
    match name {
        "read_file" | "write_file" | "edit_file" | "delete_file" | "list_files" | "stat_file" => {
            str_field("path")
        }
        "search_code" | "find_files" => str_field("pattern"),
        "git_commit" | "git_commit_push" | "git_ship" => str_field("message"),
        "git_push" => str_field("branch"),
        "git_start_task" => str_field("task"),
        "run_command" => run_command_summary(input),
        _ => None,
    }
}

/// Reconstruct the command line for a `run_command` call, mirroring
/// `parse_run_args` in `aura-exec-tools`: prefer `program` + `args`, then
/// fall back to `shell_script`, then the legacy `command` alias.
fn run_command_summary(input: &serde_json::Value) -> Option<String> {
    if let Some(program) = input.get("program").and_then(|v| v.as_str()) {
        let mut parts = vec![program.to_string()];
        if let Some(args) = input.get("args").and_then(|v| v.as_array()) {
            parts.extend(args.iter().filter_map(|a| a.as_str().map(str::to_string)));
        }
        return Some(parts.join(" "));
    }
    input
        .get("shell_script")
        .and_then(|v| v.as_str())
        .or_else(|| input.get("command").and_then(|v| v.as_str()))
        .map(str::to_string)
}

// ----------------------------------------------------------------------
// Tests
// ----------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn short_task_id_takes_first_eight() {
        assert_eq!(short_task_id("9170539f1ae70779"), "9170539f");
        assert_eq!(short_task_id("short"), "short");
    }

    #[test]
    fn short_tool_use_id_keeps_prefix_and_suffix() {
        assert_eq!(
            short_tool_use_id("toolu_01PEmY2JQVEmZh8FErm4R56d"),
            "toolu_…R56d"
        );
        assert_eq!(short_tool_use_id("toolu_short"), "toolu_short");
    }

    #[test]
    fn stream_phase_line_renders_each_phase() {
        for phase in [
            StreamPhase::Connecting,
            StreamPhase::Thinking,
            StreamPhase::Text,
            StreamPhase::ToolInput,
            StreamPhase::Ping,
        ] {
            stream_phase_line(phase, Duration::from_millis(2_300));
        }
    }

    #[test]
    fn stream_timeout_block_renders_with_and_without_phase() {
        stream_timeout_block(&StreamTimeoutView {
            elapsed_ms: 90_000,
            last_phase: Some(StreamPhase::Thinking),
            open_tool: None,
            thinking_bytes: 7_480,
            text_bytes: 0,
        });
        stream_timeout_block(&StreamTimeoutView {
            elapsed_ms: 90_000,
            last_phase: None,
            open_tool: None,
            thinking_bytes: 0,
            text_bytes: 0,
        });
        stream_timeout_block(&StreamTimeoutView {
            elapsed_ms: 240_000,
            last_phase: Some(StreamPhase::ToolInput),
            open_tool: Some("run_command"),
            thinking_bytes: 0,
            text_bytes: 12,
        });
    }

    #[test]
    fn run_command_summary_joins_program_and_args() {
        let input = serde_json::json!({
            "program": "cargo",
            "args": ["build", "--release"]
        });
        assert_eq!(
            run_command_summary(&input),
            Some("cargo build --release".to_string())
        );
    }

    #[test]
    fn run_command_summary_falls_back_to_shell_and_legacy_command() {
        let shell = serde_json::json!({ "shell_script": "echo hi && ls" });
        assert_eq!(
            run_command_summary(&shell),
            Some("echo hi && ls".to_string())
        );
        let legacy = serde_json::json!({ "command": "make test" });
        assert_eq!(run_command_summary(&legacy), Some("make test".to_string()));
    }

    #[test]
    fn tool_arg_summary_maps_each_tool_to_its_primary_field() {
        assert_eq!(
            tool_arg_summary("read_file", &serde_json::json!({ "path": "src/lib.rs" })),
            Some("src/lib.rs".to_string())
        );
        assert_eq!(
            tool_arg_summary("search_code", &serde_json::json!({ "pattern": "fn main" })),
            Some("fn main".to_string())
        );
        assert_eq!(
            tool_arg_summary("git_commit", &serde_json::json!({ "message": "fix bug" })),
            Some("fix bug".to_string())
        );
        assert_eq!(
            tool_arg_summary("get_task_context", &serde_json::json!({})),
            None
        );
    }

    #[test]
    fn tools_block_renders_status_glyphs() {
        let calls = vec![
            ToolCallInfo {
                id: "toolu_aaaaaaaa1234".into(),
                name: "read_file".into(),
                input: serde_json::json!({}),
            },
            ToolCallInfo {
                id: "toolu_bbbbbbbb5678".into(),
                name: "list_files".into(),
                input: serde_json::json!({}),
            },
        ];
        let results = vec![
            ToolCallResult {
                tool_use_id: "toolu_aaaaaaaa1234".into(),
                content: "ok".into(),
                is_error: false,
                kind: aura_core_types::ToolResultKind::Ok,
                stop_loop: false,
                file_changes: Vec::new(),
                image: None,
            },
            ToolCallResult {
                tool_use_id: "toolu_bbbbbbbb5678".into(),
                content: "boom".into(),
                is_error: true,
                kind: aura_core_types::ToolResultKind::Ok,
                stop_loop: false,
                file_changes: Vec::new(),
                image: None,
            },
        ];
        let cached: HashSet<String> = HashSet::new();
        let blocked: HashSet<String> = HashSet::new();
        // Smoke-test: tools_block emits via `tracing::info!`; just
        // exercise the rendering path.
        tools_block(&calls, &results, &cached, &blocked);
    }
}
