//! What follows the conversation while a turn is in flight: the working
//! line, and while the model thinks, the last rows of its thought as it
//! streams. The to-do list lives in the drawer above the input, not here.

use crate::renderer::text::wrap_words;
use crate::{App, Theme};
use ratatui::{
    style::Style,
    text::{Line, Span},
};

/// Rows of the running thought previewed under the working line.
const PREVIEW_ROWS: usize = 3;

/// Columns the preview is set in from the working line's start, under its
/// label after `⬢ `.
const PREVIEW_INDENT: &str = "  ";

/// Characters of the thought's last line wrapped for the preview: plenty
/// for [`PREVIEW_ROWS`] rows, so a long thought costs no more per frame.
const PREVIEW_CHARS: usize = 2048;

/// What follows the conversation while a turn is in flight: the working
/// line, then any preview of the running thought.
#[derive(Default)]
pub(super) struct LiveTail {
    pub(super) lines: Vec<Line<'static>>,
    /// Row in `lines` of the working line, which opens the turn's records
    /// when clicked.
    pub(super) status_row: Option<usize>,
}

/// The tail of a chat whose text column is `width` columns wide: the
/// working line, and under it the last [`PREVIEW_ROWS`] rows of what the
/// model is thinking, muted, while a thought the user has not opened
/// streams in.
pub(super) fn live_tail(app: &App, width: u16, theme: &Theme) -> LiveTail {
    let Some(line) = working_indicator_line(app, theme) else {
        return LiveTail::default();
    };
    let mut lines = vec![line];
    if let Some(text) = app.running_thinking() {
        let room = usize::from(width).saturating_sub(PREVIEW_INDENT.len());
        let muted = Style::default().fg(theme.colors.muted);
        lines.extend(
            thinking_preview(text, room)
                .into_iter()
                .map(|row| Line::from(Span::styled(format!("{PREVIEW_INDENT}{row}"), muted))),
        );
    }
    LiveTail {
        lines,
        status_row: Some(0),
    }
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
        let text = "one\ntwo\n\nthree\n\nfour\n";
        assert_eq!(thinking_preview(text, 40), ["two", "three", "four"]);
        assert_eq!(thinking_preview("only", 40), ["only"]);
        assert!(thinking_preview("\n \n", 40).is_empty());
    }

    #[test]
    fn a_long_line_shows_its_last_wrapped_rows() {
        let words: Vec<String> = (0..40).map(|i| format!("w{i:02}")).collect();
        let rows = thinking_preview(&words.join(" "), 12);
        assert_eq!(rows, ["w33 w34 w35", "w36 w37 w38", "w39"]);
    }

    #[test]
    fn a_cut_starts_on_a_word() {
        assert_eq!(tail_of("alpha beta gamma", 7), "gamma");
        assert_eq!(tail_of("short", 70), "short");
    }
}
