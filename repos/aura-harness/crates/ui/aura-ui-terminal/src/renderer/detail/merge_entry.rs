//! A merge of QUEUE in full over the chat ([`crate::app::EntryPanel`]),
//! headed by its id, title and state, with the close button every view
//! over the chat has:
//!
//! ```text
//! MERGE Q830 LIVE-QUEUE-TAB-RUS271                         ● RUNNING ✕
//!   ● RUNNING  2c4f9e1
//!     aura/live-queue-tab-rus271
//!     LIVE  8 min · ~4 min left
//!     …
//!   OUTPUT  full log /work/logs/q830-1.log
//!     running 2115 tests
//! ```
//!
//! The document above `OUTPUT` is QUEUE's own (`channel_queue::detail`);
//! its links and times go to the app by where they are on screen, as
//! QUEUE's do. The run's output under it is drawn straight from the run
//! ([`Source::Run`]): its rows are counted once per line as lines arrive
//! (`OutputRows`) and only the rows on screen are laid out, so a frame
//! costs the same on a run of fifty lines or fifty thousand.
//!
//! While the merge runs, the panel follows its output once scrolled to
//! its bottom, as the merge runner's panel does; scrolled up it stays
//! put and its footer says how much is below.

use super::output_copy;
use super::source::{last_page_start, output_line_rows, RunBody, RunSource, Source};
use super::{draw_frame, status_info, Drawn};
use crate::app::{EntryPanel, OutputRows, RowsKey};
use crate::components::CopyButton;
use crate::components::Info;
use crate::components::Value;
use crate::events::{MergeStateView, RunOutputView};
use crate::renderer::channel_queue::{entry_doc, link_areas, state_dot, title};
use crate::renderer::chrome::ScrollView;
use crate::renderer::header::HeaderInfo;
use crate::renderer::run_output::OutputLook;
use crate::{App, Theme};
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::Frame;
use std::time::Instant;

/// The chat panel's header over the merge: `MERGE q830 lexer`, and its
/// state by its dot.
pub(super) fn entry_header(
    app: &App,
    panel: &EntryPanel,
    theme: &Theme,
) -> (String, Option<HeaderInfo>) {
    let Some(entry) = app.merge_entry_shown() else {
        return (format!("MERGE {}", panel.entry_id), None);
    };
    let dot = state_dot(entry.state);
    let info = status_info(dot.glyph(), entry.state.label(), dot.color(theme));
    (format!("MERGE {} {}", entry.id, title(entry)), Some(info))
}

/// What a frame of the panel told the app: its links and times, when a
/// time next reads differently, and where its output's copy button went.
type EntryMarks = (
    Vec<(usize, Rect, String)>,
    Vec<(usize, Rect)>,
    Option<Instant>,
    Option<(Rect, CopyButton)>,
);

/// Draw the merge over `area`, the chat panel, its text in `rows`, and
/// tell the app where its links and times went.
pub(super) fn draw_entry(
    frame: &mut Frame,
    (area, rows, hosted): (Rect, Rect, bool),
    app: &mut App,
    theme: &Theme,
) -> Option<Drawn> {
    let panel = app.merge_entry_panel()?.clone();
    let mut output_rows = app.take_output_rows();
    let drawn = draw_shown(
        frame,
        (area, rows, hosted),
        app,
        &panel,
        &mut output_rows,
        theme,
    );
    app.put_output_rows(output_rows);
    let (drawn, (links, times, due, copy)) = drawn;
    app.set_merge_entry_marks(links, times, due);
    if let Some((area, button)) = copy {
        output_copy::record_button(app, area, button);
    }
    Some(drawn)
}

/// Draw the entry `panel` shows, or that it left the queue.
fn draw_shown(
    frame: &mut Frame,
    (area, rows, hosted): (Rect, Rect, bool),
    app: &App,
    panel: &EntryPanel,
    output_rows: &mut OutputRows,
    theme: &Theme,
) -> (Drawn, EntryMarks) {
    let width = usize::from(rows.width).max(1);
    let Some(entry) = app.merge_entry_shown() else {
        let source = gone_source(panel, width, theme);
        let (drawn, _) = draw_source(frame, (area, rows, hosted), app, &source, (0, false), theme);
        return (drawn, (Vec::new(), Vec::new(), None, None));
    };
    let queue = app.channel_queue(&panel.channel_id);
    let output = app
        .runner_logs(&panel.channel_id)
        .and_then(|logs| logs.run(&entry.id));
    let doc = entry_doc(app, (queue, entry), output, width, theme);
    let body = (output.zip(doc.output_from))
        .map(|shown| run_body(shown, panel, output_rows, (width, theme)));
    let (head, copy) = head_with_copy(app, &doc.lines, body.is_some(), (width, theme));
    let source = Source::Run(RunSource { head, body });
    let shape = (doc.lines.len(), entry.state == MergeStateView::Running);
    let (drawn, area_of) = draw_source(frame, (area, rows, hosted), app, &source, shape, theme);
    let links = link_areas(&doc, &area_of);
    let times = doc
        .times
        .iter()
        .enumerate()
        .filter_map(|(at, line)| Some((at, area_of(*line)?)))
        .collect();
    let due = doc.due.map(|due| Instant::now() + due);
    let copy = copy.and_then(|(line, column, button)| {
        let row = area_of(line)?;
        let at = |columns: usize| u16::try_from(columns).unwrap_or(u16::MAX);
        let area = Rect {
            x: row.x.saturating_add(at(column)),
            width: at(button.width()),
            ..row
        };
        Some((area, button))
    });
    (drawn, (links, times, due, copy))
}

/// The document's `lines` to draw, with the copy button after the
/// `OUTPUT` heading, its last line, when the run has `output` to copy;
/// and that line, the button's column on it and the button.
fn head_with_copy(
    app: &App,
    lines: &[Line<'static>],
    output: bool,
    (width, theme): (usize, &Theme),
) -> (Vec<Line<'static>>, Option<(usize, usize, CopyButton)>) {
    let mut head = lines.to_vec();
    let heading = head.len().checked_sub(1).filter(|_| output);
    let button = output_copy::copy_button(app);
    let copy = heading.and_then(|at| {
        let line = head.get_mut(at)?;
        let column = output_copy::add_button(line, button, (width, app.host_icons(), theme))?;
        Some((at, column, button))
    });
    (head, copy)
}

/// What the panel says of an entry that left the queue.
fn gone_source<'a>(panel: &EntryPanel, width: usize, theme: &Theme) -> Source<'a> {
    let mut info = Info::new(width, theme);
    let gone = format!("{} is no longer in the queue.", panel.entry_id);
    info.text(&gone, Value::Quiet);
    Source::Run(RunSource {
        head: info.into_lines(),
        body: None,
    })
}

/// `run` under the document from its line `from`, its kept row counts
/// brought up to date with it, `width` wide.
fn run_body<'a>(
    (run, from): (&'a RunOutputView, usize),
    panel: &EntryPanel,
    output_rows: &'a mut OutputRows,
    (width, theme): (usize, &Theme),
) -> RunBody<'a> {
    let key = RowsKey {
        channel_id: panel.channel_id.clone(),
        entry_id: panel.entry_id.clone(),
        generation: run.generation,
        width,
    };
    output_rows.sync(&key, run, |line| output_line_rows(line, width));
    RunBody {
        run,
        rows: output_rows,
        from,
        look: OutputLook::of(theme),
    }
}

/// Draw `source` scrolled as the panel is, with how it was drawn and
/// where each of its first `head` lines is on screen (its links and
/// times are only ever there). While it is `running` and scrolled up,
/// its footer says how much is below.
fn draw_source(
    frame: &mut Frame,
    (area, rows, hosted): (Rect, Rect, bool),
    app: &App,
    source: &Source<'_>,
    (head, running): (usize, bool),
    theme: &Theme,
) -> (Drawn, impl Fn(usize) -> Option<Rect>) {
    let width = usize::from(rows.width).max(1);
    let visible = usize::from(rows.height);
    let total = source.len();
    let max_scroll = last_page_start(source, width, visible);
    let follows = app.detail_follows();
    let first = if follows {
        max_scroll
    } else {
        app.detail_scroll().min(max_scroll)
    };
    let top_row = source.rows_before(first, width);
    let starts = head_starts(source, head, width);
    let (shown_lines, shown) = source.visible(first, width, visible, theme, None);
    let below = total.saturating_sub(first + shown);
    let below = (running && !follows && below > 0).then_some(below);
    let footer = footer((first, shown, total), below, theme);
    let view = ScrollView {
        total,
        visible: shown,
        first,
    };
    draw_frame(
        frame,
        (area, rows, hosted),
        footer,
        shown_lines,
        view,
        theme,
    );
    let area_of = move |line: usize| {
        let row = starts.get(line)?.checked_sub(top_row)?;
        let row = u16::try_from(row).ok().filter(|row| *row < rows.height)?;
        (line >= first).then(|| Rect {
            y: rows.y + row,
            height: 1,
            ..rows
        })
    };
    let drawn = Drawn {
        max_scroll,
        shown,
        top_row,
        view,
        thread_headers: Vec::new(),
        focus: None,
    };
    (drawn, area_of)
}

/// The row each of the first `head` lines of `source` starts on, and the
/// row after them.
fn head_starts(source: &Source<'_>, head: usize, width: usize) -> Vec<usize> {
    let mut starts = Vec::with_capacity(head + 1);
    let mut row = 0;
    for line in 0..head {
        starts.push(row);
        row += source.rows(line, width);
    }
    starts.push(row);
    starts
}

/// The footer: which lines of `total` are shown, and how many are
/// `below` while the panel doesn't follow its run.
fn footer(
    (first, shown, total): (usize, usize, usize),
    below: Option<usize>,
    theme: &Theme,
) -> Line<'static> {
    let paused = below.map_or_else(String::new, |below| {
        format!("· {below} more below, End follows ")
    });
    let range = format!("{}-{}/{total}", (first + 1).min(total), first + shown);
    Line::from(Span::styled(
        format!(" {range} {paused}"),
        Style::default().fg(theme.colors.muted),
    ))
}
