//! What follows the conversation while a turn is in flight: the working
//! line, and while the model thinks, the last rows of its thought as it
//! streams with a row under them that opens the whole thought in the
//! conversation (`app/running_thought.rs`). The to-do list lives in the
//! drawer above the input, not here.

use crate::components::IconView;
use crate::renderer::command::wrap_spans;
use crate::renderer::text::wrap_words;
use crate::{App, Theme};
use ratatui::{
    style::Style,
    text::{Line, Span},
};

/// Rows of the running thought previewed under the working line.
const PREVIEW_ROWS: usize = 6;

/// Columns the preview is set in from the working line's start, under its
/// label after `⬢ `.
const PREVIEW_INDENT: &str = "  ";

/// Characters of the thought's last line wrapped for the preview: plenty
/// for [`PREVIEW_ROWS`] rows, so a long thought costs no more per frame.
const PREVIEW_CHARS: usize = 4096;

/// The toggle row's label while the thought is folded.
pub(crate) const SHOW_THINKING: &str = "show all thinking";

/// The toggle row's label while the thought is open in the conversation.
pub(crate) const HIDE_THINKING: &str = "hide thinking";

/// What follows the conversation while a turn is in flight: the working
/// line, then any preview of the running thought and its toggle row.
#[derive(Default)]
pub(super) struct LiveTail {
    pub(super) lines: Vec<Line<'static>>,
    /// Row in `lines` of the working line, which opens the turn's records
    /// when clicked, or the running tool call while one runs
    /// ([`Self::tool_row`]).
    pub(super) status_row: Option<usize>,
    /// The working line while a tool call runs: it opens or folds the
    /// call (`App::running_tool_fold`)
    pub(super) tool_row: Option<ToolToggle>,
    /// Row in `lines` that shows or hides the whole running thought, the
    /// block the thought is in, and whether it is open
    pub(super) thought_row: Option<ThoughtToggle>,
}

/// The row under the preview that opens or folds the running thought.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ThoughtToggle {
    /// Its row in [`LiveTail::lines`]
    pub(super) row: usize,
    /// The running thought's block (`App::running_thought`)
    pub(super) block: u64,
    /// Whether the thought is open in the conversation
    pub(super) open: bool,
}

/// The working line while a tool call runs, which opens or folds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ToolToggle {
    /// Its row in [`LiveTail::lines`]
    pub(super) row: usize,
    /// The running call's block (`App::running_tool_fold`)
    pub(super) block: u64,
    /// Whether the call is open in the conversation
    pub(super) open: bool,
}

/// The tail of a chat whose text column is `width` columns wide: the
/// working line, and under it, while the model thinks, the last
/// [`PREVIEW_ROWS`] rows of its thought, muted, unless the thought is
/// open in the conversation, then the row that opens or folds it.
pub(super) fn live_tail(app: &App, width: u16, theme: &Theme) -> LiveTail {
    let Some(line) = working_indicator_line(app, theme) else {
        return LiveTail::default();
    };
    let mut lines: Vec<Line<'static>> = wrap_spans(line.spans, usize::from(width))
        .into_iter()
        .map(Line::from)
        .collect();
    let mut thought_row = None;
    if let Some(thought) = app.running_thought() {
        if !thought.open {
            let room = usize::from(width).saturating_sub(PREVIEW_INDENT.len());
            let muted = Style::default().fg(theme.colors.muted);
            lines.extend(
                thinking_preview(thought.text, room)
                    .into_iter()
                    .map(|row| Line::from(Span::styled(format!("{PREVIEW_INDENT}{row}"), muted))),
            );
        }
        if thought.open || lines.len() > 1 {
            thought_row = Some(ThoughtToggle {
                row: lines.len(),
                block: thought.block,
                open: thought.open,
            });
            lines.push(thought_toggle_line(thought.open, app.host_icons(), theme));
        }
    }
    let tool_row = app.running_tool_fold().map(|tool| ToolToggle {
        row: 0,
        block: tool.block,
        open: tool.open,
    });
    LiveTail {
        lines,
        status_row: Some(0),
        tool_row,
        thought_row,
    }
}

/// `▸ show all thinking`, or `▾ hide thinking` while the thought is
/// `open`: a fold chevron and a muted label, in line with the preview.
fn thought_toggle_line(open: bool, hosted: bool, theme: &Theme) -> Line<'static> {
    let chevron = IconView::chevron(open, theme.colors.faint).text(hosted);
    let label = if open { HIDE_THINKING } else { SHOW_THINKING };
    Line::from(vec![
        Span::raw(PREVIEW_INDENT),
        Span::styled(chevron, Style::default().fg(theme.colors.faint)),
        Span::styled(label, Style::default().fg(theme.colors.muted)),
    ])
}

/// The last [`PREVIEW_ROWS`] rows of `text` wrapped `width` columns wide,
/// its blank lines left out. Only the end of the text is wrapped.
fn thinking_preview(text: &str, width: usize) -> Vec<String> {
    let mut rows: Vec<String> = Vec::new();
    let lines = text.lines().rev().filter(|line| !line.trim().is_empty());
    for line in lines {
        let mut wrapped = wrap_words(tail_of(line.trim(), PREVIEW_CHARS), width);
        wrapped.append(&mut rows);
        rows = wrapped;
        if rows.len() >= PREVIEW_ROWS {
            break;
        }
    }
    let skip = rows.len().saturating_sub(PREVIEW_ROWS);
    rows.split_off(skip)
}

/// The last `most` characters of `line`, from a word's start when cut.
fn tail_of(line: &str, most: usize) -> &str {
    let Some((cut, _)) = line.char_indices().rev().nth(most) else {
        return line;
    };
    let rest = &line[cut..];
    rest.find(char::is_whitespace)
        .map_or(rest, |space| rest[space..].trim_start())
}

/// `⬢ Thinking… 12s` — shown below the conversation, flush with the
/// prose, while a turn is in flight and no reply text is streaming; a
/// running tool call counts its own time, and a command that has printed
/// nothing for a while says so (`· no output 45s`). It
/// stays the last line even while a group of steps is still growing above
/// it, and a band of light sweeps across its label to show work goes on.
pub(super) fn working_indicator_line<'a>(app: &App, theme: &Theme) -> Option<Line<'a>> {
    let label = format!("{}…", capitalized(&app.working_label()?));
    let label_style = Style::default();
    let mut spans = vec![Span::styled(
        "⬢ ",
        Style::default().fg(theme.colors.success),
    )];
    if theme.animate_spinners {
        spans.extend(crate::animation::shimmer_spans(
            &label,
            app.animation_frame(),
            label_style,
            (theme.colors.muted, theme.colors.foreground),
        ));
    } else {
        spans.push(Span::styled(label, label_style.fg(theme.colors.foreground)));
    }
    let (elapsed, quiet) = app.working_times();
    if let Some(elapsed) = elapsed.filter(|e| e.as_secs() > 0) {
        spans.push(Span::styled(
            format!(" {}", format_elapsed(elapsed)),
            Style::default().fg(theme.colors.muted),
        ));
    }
    if let Some(quiet) = quiet {
        spans.push(Span::styled(
            format!(" · no output {}", format_elapsed(quiet)),
            Style::default().fg(theme.colors.success),
        ));
    }
    Some(Line::from(spans))
}

/// `text` with its first letter in upper case.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// `7s`, `2m 05s`.
pub(crate) fn format_elapsed(elapsed: std::time::Duration) -> String {
    let secs = elapsed.as_secs();
    if secs < 60 {
        format!("{secs}s")
    } else {
        format!("{}m {:02}s", secs / 60, secs % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_is_the_last_rows_of_the_thought_without_blank_lines() {
        let text = "one\ntwo\n\nthree\n\nfour\nfive\n\nsix\nseven\n";
        assert_eq!(
            thinking_preview(text, 40),
            ["two", "three", "four", "five", "six", "seven"]
        );
        assert_eq!(thinking_preview("only", 40), ["only"]);
        assert!(thinking_preview("\n \n", 40).is_empty());
    }

    #[test]
    fn a_long_line_shows_its_last_wrapped_rows() {
        let words: Vec<String> = (0..40).map(|i| format!("w{i:02}")).collect();
        let rows = thinking_preview(&words.join(" "), 12);
        assert_eq!(
            rows,
            [
                "w24 w25 w26",
                "w27 w28 w29",
                "w30 w31 w32",
                "w33 w34 w35",
                "w36 w37 w38",
                "w39"
            ]
        );
    }

    #[test]
    fn a_cut_starts_on_a_word() {
        assert_eq!(tail_of("alpha beta gamma", 7), "gamma");
        assert_eq!(tail_of("short", 70), "short");
    }
}
