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
//! The document is QUEUE's own (`channel_queue::detail`); its links and
//! times go to the app by where they are on screen, as QUEUE's do.

use super::source::{last_page_start, Source};
use super::{draw_frame, status_info, Drawn};
use crate::app::EntryPanel;
use crate::components::Info;
use crate::components::Value;
use crate::renderer::channel_queue::{entry_doc, link_areas, state_dot, title};
use crate::renderer::chrome::ScrollView;
use crate::renderer::header::HeaderInfo;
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

/// Draw the merge over `area`, the chat panel, its text in `rows`, and
/// tell the app where its links and times went.
pub(super) fn draw_entry(
    frame: &mut Frame,
    (area, rows, hosted): (Rect, Rect, bool),
    app: &mut App,
    theme: &Theme,
) -> Option<Drawn> {
    let panel = app.merge_entry_panel()?.clone();
    let width = usize::from(rows.width).max(1);
    let doc = match app.merge_entry_shown() {
        Some(entry) => {
            let queue = app.channel_queue(&panel.channel_id);
            let output = app
                .runner_logs(&panel.channel_id)
                .and_then(|logs| logs.run(&entry.id));
            Some(entry_doc(app, (queue, entry), output, width, theme))
        }
        None => None,
    };
    let Some(doc) = doc else {
        let mut info = Info::new(width, theme);
        let gone = format!("{} is no longer in the queue.", panel.entry_id);
        info.text(&gone, Value::Quiet);
        app.set_merge_entry_marks(Vec::new(), Vec::new(), None);
        return Some(draw_lines(frame, (area, rows, hosted), app, info.into_lines(), theme).0);
    };
    let (drawn, area_of) = draw_lines(frame, (area, rows, hosted), app, doc.lines.clone(), theme);
    let links = link_areas(&doc, &area_of);
    let times = doc
        .times
        .iter()
        .enumerate()
        .filter_map(|(at, line)| Some((at, area_of(*line)?)))
        .collect();
    app.set_merge_entry_marks(links, times, doc.due.map(|due| Instant::now() + due));
    Some(drawn)
}

/// Draw `lines` scrolled as the panel is, with how it was drawn and where
/// each source line is on screen.
fn draw_lines(
    frame: &mut Frame,
    (area, rows, hosted): (Rect, Rect, bool),
    app: &App,
    lines: Vec<Line<'static>>,
    theme: &Theme,
) -> (Drawn, impl Fn(usize) -> Option<Rect>) {
    let source = Source::Styled(lines);
    let width = usize::from(rows.width).max(1);
    let visible = usize::from(rows.height);
    let total = source.len();
    let max_scroll = last_page_start(&source, width, visible);
    let first = app.detail_scroll().min(max_scroll);
    let top_row = source.rows_before(first, width);
    let starts: Vec<usize> = (0..=total)
        .map(|line| source.rows_before(line, width))
        .collect();
    let (shown_lines, shown) = source.visible(first, width, visible, theme, None);
    let footer = Line::from(Span::styled(
        format!(" {}-{}/{total} ", (first + 1).min(total), first + shown),
        Style::default().fg(theme.colors.muted),
    ));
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
