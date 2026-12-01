//! The Kernel panel: the kernel's records, the run's members, the policy
//! the inbox and the memories, under a KERNEL | MEMBERS | POLICIES | INBOX
//! | MEMORY header bar.

use super::chrome::{render_body_block, Body};
use super::header::{self, HeaderInfo, PanelHeader};
use super::side_list::render_empty;
use super::text::display_width;
use crate::components::{truncate_record_info, CellState};
use crate::events::{RecordStatus, RecordSummary};
use crate::view::{ListRow, ListView, RecordRow};
use crate::{
    app::{DetailView, HoverTarget, Pane, RecordsTab},
    App, PaneTab, Theme,
};
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    Frame,
};

/// Render the Kernel panel: a KERNEL | MEMBERS | POLICIES header bar, with
/// the open tab's count or permissions after the tabs, over the kernel's
/// records, the agents of the run, or the policy the kernel enforces.
pub(super) fn render_record_panel(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let hosted = app.host_chrome();
    let panel = area;
    let (bar, area) = header::split(area, hosted);
    if !hosted {
        app.set_record_tabs_area(bar);
    }
    let tab = app.records_tab();
    let hovered = match app.hover() {
        Some(HoverTarget::RecordTab(tab)) => Some(tab),
        _ => None,
    };
    let info = header_info(app, tab, theme);
    let header = PanelHeader {
        layout: RecordsTab::layout(bar.width),
        active: Some(tab),
        hovered,
        title: None,
        info,
        close: None,
        expand: None,
        scope: None,
        icon_tab: None,
        lead_icons: Vec::new(),
        hosted,
    };
    header::show(frame, app, (Pane::Records, panel, bar), &header, theme);

    let Some(inner) = render_body_block(frame, area, hosted, theme) else {
        return;
    };
    if tab == RecordsTab::Members {
        super::members::render_members(frame, area, inner, app, theme);
        return;
    }
    if tab == RecordsTab::Policies {
        super::policies::render_policies(frame, area, inner, app, theme);
        return;
    }
    if tab == RecordsTab::Inbox {
        super::inbox::render_inbox(frame, area, inner, app, theme);
        return;
    }
    if tab == RecordsTab::Memory {
        super::memory::render_memory(frame, area, inner, app, theme);
        return;
    }

    render_records(frame, area, inner, app, theme);
}

/// The open tab's count or permissions, shown after the tabs.
fn header_info(app: &App, tab: RecordsTab, theme: &Theme) -> Option<HeaderInfo> {
    match tab {
        RecordsTab::Kernel => Some(HeaderInfo::count(
            app.records().len(),
            "RECORDS",
            theme.colors.muted,
        )),
        RecordsTab::Members => {
            let count = app.members().len();
            let unit = if count == 1 { "AGENT" } else { "AGENTS" };
            Some(HeaderInfo::count(count, unit, theme.colors.muted))
        }
        RecordsTab::Policies => super::policies::header_info(app, theme),
        RecordsTab::Inbox => {
            let (unread, threads) = app.inbox_header_counts();
            Some(if unread > 0 {
                HeaderInfo::count(unread, "NEW", theme.colors.warning)
            } else {
                let unit = if threads == 1 { "THREAD" } else { "THREADS" };
                HeaderInfo::count(threads, unit, theme.colors.muted)
            })
        }
        RecordsTab::Memory => {
            let count = app.memories().len();
            let unit = if count == 1 { "MEMORY" } else { "MEMORIES" };
            Some(HeaderInfo::count(count, unit, theme.colors.muted))
        }
    }
}

/// Draw the kernel's records into `inner`, the body below the tab bar of
/// the panel bordered by `area`.
fn render_records(frame: &mut Frame, area: Rect, inner: Rect, app: &mut App, theme: &Theme) {
    if app.records().is_empty() {
        render_empty_records(frame, inner, theme);
        return;
    }

    let body = Body::list(app, area, inner);
    let visible = body.visible();
    let scroll = app.sync_records_scroll(visible);
    app.set_record_rows_area(body.rows());
    let list = records_list(app, (scroll, visible));
    let tab = PaneTab::Records(RecordsTab::Kernel);
    body.draw_list(frame, app, (tab, list), theme);
}

fn render_empty_records(frame: &mut Frame, inner: Rect, theme: &Theme) {
    render_empty(frame, inner, "No records yet.", theme);
}

/// The `visible` records on screen from index `first`, the one shown over
/// the chat selected.
fn records_list(app: &App, (first, visible): (usize, usize)) -> ListView {
    let shown =
        matches!(app.detail_view(), Some(DetailView::Record)).then(|| app.selected_record());
    let hovered = match app.hover() {
        Some(HoverTarget::RecordRow(index)) => Some(index),
        _ => None,
    };
    let rows = app
        .records()
        .iter()
        .enumerate()
        .skip(first)
        .take(visible)
        .map(|(i, record)| {
            let state = CellState::of(shown == Some(i), hovered == Some(i));
            ListRow::Record(record_row(record, state))
        })
        .collect();
    ListView {
        rows,
        first,
        total: app.records().len(),
        ..ListView::default()
    }
}

/// What `record`'s row shows, in `state`. A record without the what and
/// group columns shows its one-line summary after the kind.
fn record_row(record: &RecordSummary, state: CellState) -> RecordRow {
    let (what, detail) = if record.what.is_empty() {
        (None, &record.info)
    } else {
        let columns = (record.what.clone(), record.group.clone());
        (Some(columns), &record.detail)
    };
    RecordRow {
        state,
        seq: record.seq,
        status: record.status,
        kind: record.tx_kind.clone(),
        what,
        detail: detail.clone(),
    }
}

/// A record's row `width` columns wide: in the accent while the record is
/// shown over the chat, filled while the pointer is over it.
pub(crate) fn record_line(record: &RecordRow, width: usize, theme: &Theme) -> Line<'static> {
    let highlighted = record.state == CellState::Selected;
    let line_style = if highlighted {
        Style::default().fg(theme.colors.primary)
    } else {
        Style::default().fg(theme.colors.muted)
    };

    let hash_style = if highlighted {
        Style::default().fg(theme.colors.secondary)
    } else {
        Style::default().fg(theme.colors.muted)
    };

    let fixed_spans = record_spans(record, highlighted, line_style, theme);
    let used: usize = fixed_spans.iter().map(|s| display_width(&s.content)).sum();
    // One column for the separator space before the detail text.
    let available = width.saturating_sub(used + 1);
    let info_display = truncate_record_info(&record.detail, available);

    let mut spans = fixed_spans;
    if !info_display.is_empty() {
        spans.push(Span::styled(format!(" {info_display}"), hash_style));
    }
    if record.state == CellState::Hovered {
        let bg = theme.colors.surface_hover;
        let filled: usize = spans.iter().map(|s| display_width(&s.content)).sum();
        spans.push(Span::raw(" ".repeat(width.saturating_sub(filled))));
        for span in &mut spans {
            span.style = span.style.bg(bg);
        }
    }
    Line::from(spans)
}

/// The prefix, sequence, status and kind columns, plus the what and group
/// columns of records that have them.
fn record_spans(
    record: &RecordRow,
    highlighted: bool,
    line_style: Style,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let prefix = " ";
    let kind_style = if highlighted {
        line_style
    } else {
        Style::default().fg(record_kind_color(&record.kind, theme))
    };

    let mut fixed_spans = vec![
        Span::styled(prefix, line_style),
        Span::styled(format!("#{:<3}", record.seq), line_style),
        status_span(record.status, theme),
        Span::styled(fit_column(&record.kind, KIND_WIDTH), kind_style),
    ];
    if let Some((what, group)) = &record.what {
        let is_failure = matches!(what.as_str(), "error" | "failed");
        let what_style = if highlighted {
            line_style
        } else if is_failure {
            Style::default().fg(theme.colors.error)
        } else {
            Style::default().fg(theme.colors.list_primary)
        };
        fixed_spans.push(Span::styled(
            format!(" {}", fit_column(what, WHAT_WIDTH)),
            what_style,
        ));
        fixed_spans.push(Span::styled(
            format!(" {}", fit_column(group, GROUP_WIDTH)),
            Style::default().fg(theme.colors.muted),
        ));
    }
    fixed_spans
}

/// The status column: a glyph in the status's color.
fn status_span<'a>(status: RecordStatus, theme: &Theme) -> Span<'a> {
    let (status_text, status_color) = match status {
        RecordStatus::Ok => (" ✓ ", theme.colors.success),
        RecordStatus::Error => (" ✗ ", theme.colors.error),
        RecordStatus::Pending => (" ◌ ", theme.colors.pending),
        RecordStatus::None => (" · ", theme.colors.muted),
    };
    Span::styled(status_text, Style::default().fg(status_color))
}

/// Widths of the Record panel's kind, what and group columns.
const KIND_WIDTH: usize = 8;
const WHAT_WIDTH: usize = 11;
const GROUP_WIDTH: usize = 7;

/// `text` upper-cased and padded or cut to exactly `width` columns.
fn fit_column(text: &str, width: usize) -> String {
    let fitted = truncate_record_info(&text.to_uppercase(), width);
    let pad = width.saturating_sub(display_width(&fitted));
    format!("{fitted}{}", " ".repeat(pad))
}

/// Color for the kind column: the conversation and the model's turns in
/// the panel's gray, `list_primary`, tool activity and bookkeeping a step
/// under it.
fn record_kind_color(kind: &str, theme: &Theme) -> ratatui::style::Color {
    match kind {
        "ToolCall" | "ToolRes" | "Action" | "Complete" => theme.colors.secondary,
        "Prompt" | "Reply" | "Trigger" | "LLM" | "Spawn" => theme.colors.list_primary,
        _ => theme.colors.muted,
    }
}
