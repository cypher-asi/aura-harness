//! Boot consoles in the chat: a cloud machine coming up, or an agent
//! moving between machines. While it runs the console shows every step,
//! what is known about the machine and the newest output of the commands
//! run on it; once done it folds to its outcome and opens on a click.

mod bar;
mod step;

use super::run_output::status_verb;
use super::text::{display_width, wrap_words};
use super::MoreRows;
use crate::app::{CodeCopyHit, CopyText};
use crate::components::{
    boot_duration as duration, wait_clock, BootConsole, BootStep, BootWait, IconView, MoreSection,
    CODE_COPY,
};
use crate::events::BootStageState;
use crate::Theme;
use bar::bar_line;
use ratatui::{
    style::Style,
    text::{Line, Span},
};

/// Columns before a console's marker.
const INDENT: &str = "  ";

/// Columns before a step, a fact or a log line.
const BODY: &str = "    ";

/// Widest a fact's key column gets.
const MAX_KEY_WIDTH: usize = 14;

/// Narrowest a console is drawn with its copy button.
const MIN_COPY_WIDTH: usize = 40;

/// Quiet this long, a running console's header says how long, ms.
const QUIET_AFTER_MS: u64 = 15_000;

/// Quiet this long, it says so in the warning color, ms.
const QUIET_WARN_MS: u64 = 60_000;

/// The copy button on `console`'s header, drawn `width` columns wide.
pub(super) fn boot_copy(console: &BootConsole, width: usize) -> Option<CodeCopyHit> {
    // The button takes the same columns whether its icon is hosted.
    let button = CODE_COPY.width();
    (width >= MIN_COPY_WIDTH).then(|| CodeCopyHit {
        line: 0,
        x: u16::try_from(width - button).unwrap_or(0),
        width: u16::try_from(button).unwrap_or(0),
        text: CopyText::BootLog(console.id.clone()),
    })
}

/// The outcome summary as drawn `width` columns wide.
fn summary_rows(console: &BootConsole, summary: &str, width: usize) -> Vec<String> {
    let width = width.saturating_sub(BODY.len()).max(10);
    if let Some(machine) = console
        .fact("machine")
        .filter(|id| id.starts_with("aura-vm-"))
    {
        // The full ID is already in the expandable facts and copied log.
        let summary = summary.replace(
            &format!("node {machine} managed readiness task failed: "),
            "VM readiness: ",
        );
        return wrap_words(&summary, width);
    }
    wrap_words(summary, width)
}

/// The lines of a finished `console`, drawn `width` columns wide, that
/// open or close it on a click: its header and outcome. Empty while it
/// runs, as it then shows everything.
pub(super) fn boot_fold_rows(console: &BootConsole, width: usize) -> std::ops::Range<usize> {
    let Some(outcome) = &console.outcome else {
        return 0..0;
    };
    0..1 + summary_rows(console, &outcome.summary, width).len()
}

/// The header, with the copy button at its right end when there is room,
/// its icon the front end's own when `hosted`.
fn header_line(
    console: &BootConsole,
    expanded: bool,
    spinner: &str,
    (width, hosted): (usize, bool),
    theme: &Theme,
) -> Line<'static> {
    let header = header(console, (expanded, hosted), spinner, theme);
    if width < MIN_COPY_WIDTH {
        return clip(header, width);
    }
    let room = width - CODE_COPY.width();
    let mut header = clip(header, room - 1);
    let pad = room - header.width();
    header.spans.push(Span::raw(" ".repeat(pad)));
    header
        .spans
        .push(CODE_COPY.span(theme, hosted, Style::default()));
    header
}

/// `text` cut to `width` columns, with `…` where it was cut.
fn fit(text: &str, width: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    if display_width(text) <= width {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        if used + w + 1 > width {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

/// `line` cut to `width` columns, its last span ending in `…` where it
/// was cut.
fn clip(line: Line<'static>, width: usize) -> Line<'static> {
    if line.width() <= width {
        return line;
    }
    let mut spans = Vec::new();
    let mut left = width;
    for span in line.spans {
        let w = display_width(&span.content);
        if w < left {
            left -= w;
            spans.push(span);
            continue;
        }
        if left > 0 {
            spans.push(Span::styled(fit(&span.content, left), span.style));
        }
        break;
    }
    Line::from(spans)
}

/// Lines for `console` drawn `width` columns wide, and the row that loads
/// earlier log lines, if any. `spinner` turns in the header and on the
/// running step.
pub(super) fn boot_lines(
    console: &BootConsole,
    expanded: bool,
    spinner: &str,
    (width, hosted): (usize, bool),
    theme: &Theme,
) -> (Vec<Line<'static>>, MoreRows) {
    let mut lines = vec![header_line(
        console,
        expanded,
        spinner,
        (width, hosted),
        theme,
    )];
    if console.is_running() {
        lines.push(bar_line(console, width, theme));
    }
    if let Some(outcome) = &console.outcome {
        let color = if outcome.ok {
            theme.colors.secondary
        } else {
            theme.colors.error
        };
        for row in summary_rows(console, &outcome.summary, width) {
            lines.push(Line::from(vec![
                Span::raw(BODY),
                Span::styled(row, Style::default().fg(color)),
            ]));
        }
        if !expanded {
            return (lines, MoreRows::new());
        }
    }
    lines.extend(
        step_lines(console, spinner, width, theme)
            .into_iter()
            .map(|line| clip(line, width)),
    );
    let facts = fact_lines(console, width, theme);
    if !facts.is_empty() {
        lines.push(Line::default());
        lines.extend(facts);
    }
    let log = log_lines(console, width, theme);
    let mut more = MoreRows::new();
    if !log.is_empty() {
        lines.push(Line::default());
        if console.hidden() > 0 && console.can_show() > 0 {
            more.push((lines.len(), MoreSection::BootLog));
        }
        lines.extend(log);
    }
    (lines, more)
}

fn header(
    console: &BootConsole,
    (expanded, hosted): (bool, bool),
    spinner: &str,
    theme: &Theme,
) -> Line<'static> {
    let faint = Style::default().fg(theme.colors.faint);
    let mut spans: Vec<Span<'static>> = Vec::new();
    match &console.outcome {
        None => spans.push(Span::styled(
            format!("{INDENT}{spinner} "),
            Style::default().fg(theme.colors.success),
        )),
        Some(outcome) => {
            let chevron = IconView::chevron(expanded, theme.colors.faint);
            spans.push(Span::styled(INDENT, faint));
            spans.push(chevron.span(hosted, Style::default()));
            spans.push(if outcome.ok {
                Span::styled("✓ ", Style::default().fg(theme.colors.success))
            } else {
                Span::styled("✗ ", Style::default().fg(theme.colors.error))
            });
        }
    }
    spans.push(Span::styled(
        console.title.clone(),
        Style::default().fg(theme.colors.text),
    ));
    if let Some(detail) = step::header_detail(console) {
        spans.push(Span::styled(format!("  ·  {detail}"), faint));
    }
    spans.push(Span::styled(
        format!("  ·  {}", duration(console.elapsed_ms())),
        faint,
    ));
    // A boot that hears nothing for a while says so, so a stall shows.
    let quiet = console.quiet_ms();
    if let Some(note) = step::quiet_note(console, quiet) {
        let style = if quiet >= QUIET_WARN_MS {
            Style::default().fg(theme.colors.warning)
        } else {
            faint
        };
        spans.push(Span::styled(format!("  ·  {note}"), style));
    }
    Line::from(spans)
}

fn step_lines(
    console: &BootConsole,
    spinner: &str,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for step in &console.steps {
        let repeated = matches!(&step.state, BootStageState::Failed(reason)
            if !reason.is_empty() && console.outcome.as_ref().is_some_and(|end| end.summary.contains(reason.as_str())));
        lines.push(step_line(step, spinner, theme, repeated));
        if let Some(wait) = step
            .waiting
            .as_ref()
            .filter(|_| step.state == BootStageState::Running)
        {
            lines.extend(wait_lines(wait, width, theme));
        }
    }
    lines
}

/// `↳ boxd is creating aura-1 · 42.0s of 3m 00s`: what a running step
/// waits on, its clock turning to a warning near its limit and past it.
fn wait_lines(wait: &BootWait, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let faint = Style::default().fg(theme.colors.faint);
    let waited = wait.waited_ms();
    let clock = wait_clock(wait);
    let indent = width
        .saturating_sub(display_width(&clock))
        .min(BODY.len() + 4);
    let (clock, style) = match wait.limit_ms {
        Some(limit) if waited >= limit => (
            format!("{clock}, past its time limit"),
            Style::default().fg(theme.colors.error),
        ),
        Some(limit) if waited.saturating_mul(4) >= limit.saturating_mul(3) => {
            (clock, Style::default().fg(theme.colors.warning))
        }
        _ => (clock, faint),
    };
    let mut lines = Vec::new();
    let room = width.saturating_sub(BODY.len() + 4).max(1);
    for row in wrap_words(&wait.what, room) {
        let lead = if lines.is_empty() { "↳ " } else { "  " };
        lines.push(Line::from(vec![
            Span::styled(format!("{BODY}  {lead}"), faint),
            Span::styled(row, Style::default().fg(theme.colors.muted)),
        ]));
    }
    // Keep the elapsed time and limit together, even in a narrow chat.
    let suffix = format!("  ·  {clock}");
    if let Some(line) = lines
        .last_mut()
        .filter(|l| l.width() + display_width(&suffix) <= width)
    {
        line.spans.push(Span::styled(suffix, style));
    } else {
        for row in wrap_words(&clock, width - indent) {
            lines.push(Line::styled(format!("{}{row}", " ".repeat(indent)), style));
        }
    }
    lines
}

fn step_line(step: &BootStep, spinner: &str, theme: &Theme, repeated: bool) -> Line<'static> {
    let (mark, mark_style, note, note_style) = step_mark(step, spinner, theme);
    let red = crate::renderer::failure_color(theme);
    let label_style = match step.state {
        BootStageState::Pending => Style::default().fg(theme.colors.faint),
        BootStageState::Running => Style::default().fg(theme.colors.text),
        BootStageState::Failed(_) => Style::default().fg(red),
        _ => Style::default().fg(theme.colors.secondary),
    };
    let mut spans = vec![
        Span::raw(BODY),
        Span::styled(format!("{mark} "), mark_style),
        Span::styled(step.label.clone(), label_style),
    ];
    if let Some(progress) = step::progress_note(step) {
        spans.push(Span::styled(
            format!("  {progress}"),
            Style::default().fg(theme.colors.muted),
        ));
    }
    if let Some(note) = note.filter(|_| !repeated) {
        spans.push(Span::styled(format!("  {note}"), note_style));
    }
    Line::from(spans)
}

/// A step's mark and its style, and the note after it and its style:
/// its time, how long it took, why it was skipped or failed.
fn step_mark(
    step: &BootStep,
    spinner: &str,
    theme: &Theme,
) -> (String, Style, Option<String>, Style) {
    let faint = Style::default().fg(theme.colors.faint);
    let green = Style::default().fg(theme.colors.success);
    let red = Style::default().fg(crate::renderer::failure_color(theme));
    match &step.state {
        BootStageState::Pending => ("·".to_string(), faint, None, faint),
        BootStageState::Running => {
            let (running, slow) = step::running_note(step);
            let style = if slow {
                Style::default().fg(theme.colors.warning)
            } else {
                faint
            };
            (spinner.to_string(), green, running, style)
        }
        BootStageState::Done { ms } => ("✓".to_string(), green, Some(duration(*ms)), faint),
        BootStageState::Skipped(reason) => (
            "–".to_string(),
            faint,
            Some(format!("skipped: {reason}")),
            faint,
        ),
        BootStageState::Failed(reason) => ("✗".to_string(), red, Some(reason.clone()), red),
    }
}

fn fact_lines(console: &BootConsole, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let key_width = console
        .facts
        .iter()
        .map(|(key, _)| display_width(key))
        .max()
        .unwrap_or(0)
        .min(MAX_KEY_WIDTH);
    let value_width = width.saturating_sub(BODY.len() + key_width + 2).max(16);
    let mut lines = Vec::new();
    for (key, value) in &console.facts {
        let key = fit(key, key_width);
        let pad = key_width.saturating_sub(display_width(&key));
        for (i, row) in wrap_words(value, value_width).into_iter().enumerate() {
            let lead = if i == 0 {
                format!("{key}{}  ", " ".repeat(pad))
            } else {
                " ".repeat(key_width + 2)
            };
            lines.push(Line::from(vec![
                Span::raw(BODY),
                Span::styled(lead, Style::default().fg(theme.colors.muted)),
                Span::styled(row, Style::default().fg(theme.colors.text)),
            ]));
        }
    }
    lines
}

/// The log as far back as it is shown, under a row saying how many
/// lines come before, which loads more of them when clicked.
fn log_lines(console: &BootConsole, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let faint = Style::default().fg(theme.colors.faint);
    let shown = console.log_shown();
    let hidden = console.hidden();
    let text_width = width.saturating_sub(BODY.len() + 2).max(10);
    let mut lines = Vec::new();
    if hidden > 0 {
        let spans = vec![
            Span::raw(BODY),
            Span::styled(format!("│ … {hidden} earlier lines"), faint),
        ];
        lines.push(clip(Line::from(spans), width));
    }
    let skipped = console.log.len() - shown;
    for line in console
        .earlier
        .iter()
        .chain(console.log.iter().skip(skipped))
    {
        let mut spans = vec![Span::raw(BODY), Span::styled("│ ", faint)];
        spans.extend(log_spans(&line.text, theme));
        lines.push(clip(Line::from(spans), BODY.len() + 2 + text_width));
    }
    lines
}

/// A line of command output in color: the command run, build tools'
/// status verbs, warnings and errors stand out; the rest is quiet.
fn log_spans(text: &str, theme: &Theme) -> Vec<Span<'static>> {
    let plain = |s: &str, color| Span::styled(s.to_string(), Style::default().fg(color));
    let bold = |s: &str, color| Span::styled(s.to_string(), Style::default().fg(color));
    if let Some(command) = text.strip_prefix("$ ") {
        return vec![
            plain("$ ", theme.colors.faint),
            plain(command, theme.colors.text),
        ];
    }
    if let Some((indent, verb, rest)) = status_verb(text) {
        let mut spans = vec![
            Span::raw(indent.to_string()),
            bold(verb, theme.colors.success),
            Span::raw(" "),
        ];
        // `name v1.2.3 (/path)`: the name brighter than what follows.
        let (name, tail) = rest.split_once(' ').unwrap_or((rest, ""));
        spans.push(plain(name, theme.colors.text));
        if !tail.is_empty() {
            spans.push(plain(&format!(" {tail}"), theme.colors.muted));
        }
        return spans;
    }
    for (word, color) in [
        ("error", theme.colors.error),
        ("warning", theme.colors.warning),
    ] {
        if let Some(rest) = text.strip_prefix(word) {
            if rest.starts_with(':') || rest.starts_with('[') {
                return vec![bold(word, color), plain(rest, theme.colors.text)];
            }
        }
    }
    vec![plain(text, theme.colors.muted)]
}

#[cfg(test)]
mod stage_tests;
#[cfg(test)]
mod tests;
