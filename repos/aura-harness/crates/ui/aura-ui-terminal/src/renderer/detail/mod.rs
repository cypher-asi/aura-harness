//! A record, sandbox file, merge or other view shown in place of the
//! chat panel.
//!
//! The view covers exactly the chat panel's rectangle, scrolls by source
//! line, and hard-wraps long lines so code keeps its indentation. A file
//! has a vim cursor the view follows.

mod file;
mod highlight;
mod merge_entry;
mod output_copy;
mod source;
mod wrap;

use super::chat_panel::{chat_scrollbar, chat_text_column};
use super::chrome::{body_block, pad_sides, render_scrollbar, ScrollView};
use super::header::{HeaderInfo, Title};
use super::inbox::thread_lines;
use super::overlays::{record_detail_lines, record_status};
use super::processes::{process_detail_lines, status_glyph};
use crate::app::file_view::{FileBody, FileView, MAX_PREVIEW_BYTES};
use crate::app::scrollbar::ScrollTarget;
use crate::app::{least_runway, DetailView};
use crate::components::truncate_record_info;
use crate::{App, Theme};
use aura_core_types::attachments::format_size;
use aura_ui_widgets::zui_look::{cell_lines, frame as zui_frame};
use file::draw_file;
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    Frame,
};
use source::{last_page_start, RunSource, Source};

/// The header's status: `icon` and `label` in `color`, or just the icon
/// when space is short.
fn status_info(icon: &str, label: &str, color: Color) -> HeaderInfo {
    HeaderInfo {
        text: format!("{icon} {}", label.to_uppercase()),
        short: icon.to_string(),
        color,
    }
}

/// The chat panel's header while a view covers its body: what is open on
/// the left, its status and a close button on the right. `None` leaves the
/// CHAT | TERMINAL tabs.
///
/// ```text
/// │ RECORD #60               ✓ POLICY ✕ │
/// │ src/main.rs             100 LINES ✕ │
/// ```
pub(super) fn detail_header(app: &App, theme: &Theme) -> Option<(String, Option<HeaderInfo>)> {
    match app.detail_view()? {
        DetailView::Record => record_header(app, theme),
        DetailView::File(file) => Some(file_header(file, theme)),
        DetailView::Process(process) => Some(process_header(process, theme)),
        DetailView::Graph => Some(super::graph::graph_header(app, theme)),
        DetailView::Thread(view) => {
            let count = app.thread_messages(&view.thread_id).len();
            let unit = if count == 1 { "MESSAGE" } else { "MESSAGES" };
            let title = format!("THREAD {}", truncate_record_info(&view.subject, 40));
            Some((title, Some(HeaderInfo::count(count, unit, theme))))
        }
        DetailView::Plan(doc) => {
            let (closed, total) = doc.progress();
            let title = format!("PLAN {}", truncate_record_info(&doc.title, 40));
            Some((
                title,
                Some(HeaderInfo::count(
                    format!("{closed}/{total}"),
                    "TODOS",
                    theme,
                )),
            ))
        }
        DetailView::MergeRunner(panel) => {
            Some(super::merge_runner::runner_header(app, panel, theme))
        }
        DetailView::MergeEntry(panel) => Some(merge_entry::entry_header(app, panel, theme)),
        DetailView::Instance(code) => Some(super::programmed::instance_header(app, code, theme)),
    }
}

/// `title`, from [`detail_header`] or a member's chat, as the bar draws
/// it: a file's or an image's path keeps its case, anything else is in
/// capitals.
pub(super) fn bar_title<'a>(app: &App, title: &'a str) -> Title<'a> {
    match app.detail_view() {
        Some(DetailView::File(_)) => Title::Path(title),
        _ => Title::Name(title),
    }
}

/// The selected record's header: `RECORD #seq` and its status.
fn record_header(app: &App, theme: &Theme) -> Option<(String, Option<HeaderInfo>)> {
    let record = app.selected_record_data()?;
    let (icon, color) = record_status(record, theme);
    let info = status_info(icon, &record.tx_kind, color);
    Some((format!("RECORD #{}", record.seq), Some(info)))
}

/// A process's header: its kind and label, and its status.
fn process_header(
    process: &crate::events::ProcessSummary,
    theme: &Theme,
) -> (String, Option<HeaderInfo>) {
    let (icon, color) = status_glyph(process.status, theme);
    let title = format!(
        "{} {}",
        process.kind.label().to_uppercase(),
        truncate_record_info(&process.label, 40)
    );
    (
        title,
        Some(status_info(icon, process.status.label(), color)),
    )
}

/// A file's header: its title, and its line count unless it is empty
/// (with how much of the file that is when only its first part shows);
/// for media, its kind and size.
fn file_header(file: &FileView, theme: &Theme) -> (String, Option<HeaderInfo>) {
    let info = match &file.body {
        FileBody::Text(_) if file.cut_from.is_some() => {
            let whole = format_size(file.cut_from.unwrap_or_default());
            let shown = format_size(MAX_PREVIEW_BYTES);
            Some(HeaderInfo::fact(
                format!("FIRST {shown} OF {whole}"),
                whole,
                theme,
            ))
        }
        FileBody::Text(text) => {
            let lines = file.body.lines().len();
            let unit = if lines == 1 { "LINE" } else { "LINES" };
            (!text.is_empty()).then(|| HeaderInfo::count(lines, unit, theme))
        }
        FileBody::Note(_) => None,
        FileBody::Media(media) => Some(HeaderInfo::count(
            format_size(media.bytes),
            &media.kind().label().to_uppercase(),
            theme,
        )),
    };
    (file.title.clone(), info)
}

/// Draw the open record or file over `area`, the chat panel.
pub(super) fn render_detail_view(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    if app.detail_view().is_some() {
        app.set_chat_rows(None);
        app.set_chat_scrollbar(None, frame.buffer_mut());
    }
    if app.detail_view() == Some(&DetailView::Graph) {
        super::graph::render_graph(frame, area, app, theme);
        return;
    }
    let hosted = app.host_chrome();
    let rows = pad_sides(body_block(hosted, theme).inner(area));
    let (text, bounds) = draw_text_view(frame, (area, rows, hosted), app, theme);
    if let Some(drawn) = bounds {
        apply_drawn(frame, app, (area, text), drawn);
    }
}

/// Draw a plan, file or record, with the rect its text sits in.
fn draw_text_view(
    frame: &mut Frame,
    (area, rows, hosted): (Rect, Rect, bool),
    app: &mut App,
    theme: &Theme,
) -> (Rect, Option<Drawn>) {
    // A plan's text sits in the chat's column, so selection and the
    // scrollbar follow that column rather than the detail view's rows.
    let mut text = rows;
    let bounds = if matches!(app.detail_view(), Some(DetailView::Plan(_))) {
        super::plan_doc::draw_plan(frame, (area, rows, hosted), app, theme).map(|plan| {
            text = plan.column;
            Drawn {
                max_scroll: plan.max_scroll,
                shown: plan.shown,
                top_row: plan.first,
                view: plan.view,
                thread_headers: Vec::new(),
                focus: None,
            }
        })
    } else if matches!(app.detail_view(), Some(DetailView::MergeEntry(_))) {
        merge_entry::draw_entry(frame, (area, rows, hosted), app, theme)
    } else {
        if sits_in_chat_column(app.detail_view()) {
            text = chat_text_column(area, rows, hosted, theme);
        }
        match app.file_view_mut() {
            Some((file, scroll)) => {
                Some(draw_file(frame, (area, rows, hosted), file, scroll, theme))
            }
            None => draw_record(frame, (area, text, hosted), app, theme),
        }
    };
    (text, bounds)
}

/// Whether `view` lays its text out in the chat's text column, as inset
/// as an agent's chat: the programmed agents' panels, which stand in for
/// an agent's chat.
const fn sits_in_chat_column(view: Option<&DetailView>) -> bool {
    matches!(
        view,
        Some(DetailView::MergeRunner(_) | DetailView::Instance(_))
    )
}

/// Tell `app` where the view was drawn: its bounds, rows and scrollbar.
fn apply_drawn(frame: &mut Frame, app: &mut App, (area, text): (Rect, Rect), mut drawn: Drawn) {
    if matches!(app.detail_view(), Some(DetailView::Thread(_))) {
        app.set_thread_header_rows(std::mem::take(&mut drawn.thread_headers));
    }
    app.runner_panel_drawn(drawn.max_scroll, drawn.focus);
    app.set_detail_bounds(drawn.max_scroll, drawn.shown);
    app.set_chat_rows(Some((text, drawn.top_row)));
    let scrollbar = chat_scrollbar(
        ScrollTarget::Detail,
        (area, text),
        drawn.view,
        drawn.max_scroll,
    );
    app.set_chat_scrollbar(scrollbar, frame.buffer_mut());
}

/// How a record or file was drawn over the chat panel.
struct Drawn {
    /// Largest useful scroll, in source lines
    max_scroll: usize,
    /// Source lines on screen
    shown: usize,
    /// Wrapped row on top of the view
    top_row: usize,
    /// What its scrollbar shows
    view: ScrollView,
    /// For a thread, the wrapped row of each message header, from the
    /// top of the content, with the message's id
    thread_headers: Vec<(usize, u64)>,
    /// For the merge runner's panel, the source line of the run it keeps
    /// on top
    focus: Option<usize>,
}

/// A record's, process's, thread's or runner panel's lines, for a thread
/// the line of each message header with its id, and for the panel the
/// line of the run it keeps on top.
type RecordLines<'a> = (Vec<Line<'a>>, Vec<(usize, u64)>, Option<usize>);

/// The lines of what `draw_record` shows; `None` for views drawn elsewhere.
fn record_lines<'a>(app: &'a App, rows: Rect, theme: &'a Theme) -> Option<RecordLines<'a>> {
    match app.detail_view()? {
        DetailView::Record => {
            let record = app.selected_record_data()?;
            let lines = record_detail_lines(record, usize::from(rows.width), theme);
            Some((lines, Vec::new(), None))
        }
        DetailView::Process(process) => {
            let lines = process_detail_lines(process, usize::from(rows.width), theme);
            Some((lines, Vec::new(), None))
        }
        DetailView::Thread(view) => {
            let (lines, headers) = thread_lines(app, view, rows.width, theme);
            Some((lines, headers, None))
        }
        DetailView::MergeRunner(panel) => {
            let (lines, focus) = super::merge_runner::runner_lines(app, panel, rows.width, theme);
            Some((lines, Vec::new(), focus))
        }
        DetailView::Instance(code) => {
            let now = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or(0);
            let lines = super::programmed::instance_lines(app, code, rows.width, now, theme);
            Some((lines, Vec::new(), None))
        }
        // Drawn by `plan_doc::draw_plan`, `draw_file`, `merge_entry` and
        // their own.
        DetailView::Plan(_)
        | DetailView::File(_)
        | DetailView::Graph
        | DetailView::MergeEntry(_) => None,
    }
}

/// `lines` to draw: the runner panel's run output wraps at words, under
/// each line's text, and ends on the runway; records, processes and
/// threads keep their wrapping.
fn record_source<'a>(app: &App, lines: Vec<Line<'a>>, height: u16) -> Source<'a> {
    if app.runner_panel().is_some() {
        Source::Run(RunSource {
            head: lines,
            body: None,
            runway: least_runway(usize::from(height)),
        })
    } else {
        Source::Styled(lines)
    }
}

/// The footer: which of `content` lines of text are shown, `shown` from
/// `first` (a run's runway is no text), and how many are `below` while a
/// panel over a run doesn't follow it.
fn footer(
    (first, shown, content): (usize, usize, usize),
    below: Option<usize>,
    theme: &Theme,
) -> Line<'static> {
    let paused = below.map_or_else(String::new, |below| {
        format!("· {below} more below, End follows ")
    });
    let last = (first + shown).min(content);
    let range = format!("{}-{last}/{content}", (first + 1).min(content));
    Line::from(Span::styled(
        format!(" {range} {paused}"),
        Style::default().fg(theme.colors.muted),
    ))
}

/// Draw the highlighted record.
fn draw_record(
    frame: &mut Frame,
    (area, rows, hosted): (Rect, Rect, bool),
    app: &App,
    theme: &Theme,
) -> Option<Drawn> {
    let (lines, headers, focus) = record_lines(app, rows, theme)?;
    let source = record_source(app, lines, rows.height);
    let width = usize::from(rows.width).max(1);
    let thread_headers = headers
        .into_iter()
        .map(|(line, id)| (source.rows_before(line, width), id))
        .collect();
    let visible = usize::from(rows.height);
    let total = source.len();
    let max_scroll = last_page_start(&source, width, visible);
    let first = match focus {
        Some(line) => line.min(max_scroll),
        None if app.detail_follows() => max_scroll,
        None => app.detail_scroll().min(max_scroll),
    };
    let (lines, shown) = source.visible(first, width, visible, theme, None);

    let content = source.content_len();
    let below = content.saturating_sub(first + shown);
    let paused = app.runner_panel().is_some() && !app.detail_follows() && below > 0;
    let footer = footer((first, shown, content), paused.then_some(below), theme);
    let view = ScrollView {
        total,
        visible: shown,
        first,
    };
    draw_frame(frame, (area, rows, hosted), footer, lines, view, theme);
    Some(Drawn {
        max_scroll,
        shown,
        top_row: source.rows_before(first, width),
        view,
        thread_headers,
        focus,
    })
}

/// The chat panel's body border around `lines`, with `footer` on its
/// bottom edge; the header bar above names what is shown.
fn draw_frame(
    frame: &mut Frame,
    (area, rows, hosted): (Rect, Rect, bool),
    footer: Line<'_>,
    lines: Vec<Line<'_>>,
    view: ScrollView,
    theme: &Theme,
) {
    let block = body_block(hosted, theme).title_bottom(footer);
    zui_frame::clear(frame.buffer_mut(), area);
    block.draw(frame.buffer_mut(), area, theme);
    cell_lines::paragraph(frame.buffer_mut(), rows, lines, (0, false));
    render_scrollbar(frame, area, rows, view, theme);
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod wrap_tests;
