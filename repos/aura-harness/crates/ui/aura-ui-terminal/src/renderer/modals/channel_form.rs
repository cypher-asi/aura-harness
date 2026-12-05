//! The channel form: the slug, title, description and project fields,
//! and where the members the channel starts run.
//!
//! ```text
//! ┌ NEW CHANNEL ───────────────────────────┐
//! │                                        │
//! │  › Slug                                │
//! │      zode█                             │
//! │    Title                               │
//! │      zode                              │
//! │    Description                         │
//! │                                        │
//! │    Project                             │
//! │      ‹ Zode ›                          │
//! │      ~/code/zode                       │
//! │    Agents run                          │
//! │      ‹ Locally ›                       │
//! │      New members run on this computer  │
//! │                                        │
//! └────────────────────────────────────────┘
//! ```
//!
//! An empty title of a new channel shows the slug it defaults to, muted.
//! A refused slug's rule is the status line, once one is typed. Editing a
//! channel titles the box `EDIT #slug` and shows the slug muted, as it
//! cannot change. Under where agents run is what that means for the
//! members the channel starts, or, in the error color while the cloud is
//! chosen without a project, that it needs one.

use super::super::hud::{notice_icon, truncate};
use super::super::text::display_width;
use super::with_notice;
use crate::app::channel_form::{ChannelField, ChannelForm, FormMode, NEW_PROJECT_HINT, SLUG_HINT};
use crate::app::{FieldCells, FieldId, NotificationType};
use crate::components::line_view::{caret_spans, shown_spans, window};
use crate::components::{Modal, ModalArea};
use crate::host::PlacementView;
use crate::{App, Theme};
use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
    Frame,
};

/// Columns a field's value is indented by.
const INDENT: &str = "    ";
/// What the form says under "In the cloud" without a project.
const CLOUD_NEEDS_PROJECT: &str = "Needs a project: choose one above";

/// How a channel's placement reads, in the form and in INFO.
pub(in crate::renderer) const fn placement_name(placement: PlacementView) -> &'static str {
    match placement {
        PlacementView::Local => "Locally",
        PlacementView::Cloud => "In the cloud",
    }
}

/// Draw the form, if it is open.
pub(super) fn render(frame: &mut Frame, app: &mut App, theme: &Theme) -> Option<ModalArea> {
    let form = app.channel_form()?;
    let screen = frame.area();
    let modal = Modal::new(title(form), theme);
    let modal = if slug_refused(form) {
        let (icon, color) = notice_icon(NotificationType::Error, theme);
        modal.status(format!("{icon} Slug: {SLUG_HINT}"), color)
    } else {
        with_notice(modal, app, theme)
    };
    let width = modal.body_width(screen);
    let mut lines = Vec::new();
    let mut texts = Vec::new();
    for field in ChannelField::ALL {
        lines.push(label_line(form, field, theme));
        match field {
            ChannelField::Project => {
                lines.push(chooser_line(
                    form,
                    field,
                    form.project_label(),
                    theme,
                    width,
                ));
                lines.push(project_folder_line(form, theme, width));
            }
            ChannelField::Placement => {
                let name = placement_name(form.placement());
                lines.push(chooser_line(form, field, name, theme, width));
                lines.push(placement_detail_line(form, theme, width));
            }
            _ => {
                let start = app.field_start(FieldId::ChannelForm(field));
                let (line, shown) = value_line(form, (field, start), theme, width);
                texts.push((field, lines.len(), shown.start));
                lines.push(line);
            }
        }
    }
    let area = modal.render(frame.buffer_mut(), screen, lines);
    record_fields(app, &area, &texts, width);
    Some(area)
}

/// Record where each text field's value went in the form's body `area`,
/// its `index`-th line, for the pointer.
fn record_fields(
    app: &mut App,
    area: &ModalArea,
    texts: &[(ChannelField, usize, usize)],
    width: usize,
) {
    let room = u16::try_from(width.saturating_sub(INDENT.len()).max(1)).unwrap_or(u16::MAX);
    let indent = u16::try_from(INDENT.len()).unwrap_or(0);
    for &(field, index, start) in texts {
        let Some(y) = u16::try_from(index)
            .ok()
            .and_then(|i| area.body.y.checked_add(i))
        else {
            continue;
        };
        if y >= area.body.bottom() {
            continue;
        }
        app.record_text_field(FieldCells {
            id: FieldId::ChannelForm(field),
            x: area.body.x.saturating_add(indent),
            y,
            room: room.min(area.body.width.saturating_sub(indent)),
            start,
        });
    }
}

/// Whether the slug typed is refused. An empty one is not, yet.
fn slug_refused(form: &ChannelForm) -> bool {
    !form.slug_is_valid() && !form.text(ChannelField::Slug).is_empty()
}

/// The box's title: `NEW CHANNEL`, or `EDIT #slug` while editing.
fn title(form: &ChannelForm) -> String {
    match form.mode() {
        FormMode::Create => "NEW CHANNEL".to_string(),
        FormMode::Edit { slug, .. } => format!("EDIT #{slug}"),
    }
}

/// A field's label: lit while the field has the cursor, in the content
/// gray while it can take it, muted when it cannot.
fn label_line(form: &ChannelForm, field: ChannelField, theme: &Theme) -> Line<'static> {
    let focused = form.focus() == field;
    let marker = if focused { "› " } else { "  " };
    let color = if focused {
        theme.colors.primary
    } else if form.is_focusable(field) {
        theme.colors.text
    } else {
        theme.colors.muted
    };
    Line::from(vec![
        Span::styled(marker, Style::default().fg(theme.colors.primary)),
        Span::styled(field.label(), Style::default().fg(color)),
    ])
}

/// A text field's text and the bytes of it shown, from byte `start`
/// while the caret is in view, the caret's cell lit in the focused one.
/// An empty title of a new channel shows the slug it will default to,
/// muted, and the slug of a channel being edited is muted, as it cannot
/// change.
fn value_line(
    form: &ChannelForm,
    (field, start): (ChannelField, usize),
    theme: &Theme,
    width: usize,
) -> (Line<'static>, std::ops::Range<usize>) {
    let text = form.text(field);
    let muted = Style::default().fg(theme.colors.muted);
    let style = if form.is_focusable(field) {
        Style::default().fg(theme.colors.foreground)
    } else {
        muted
    };
    let room = width.saturating_sub(INDENT.len()).max(1);
    let mut spans = vec![Span::raw(INDENT)];
    if form.focus() == field {
        let cursor = form.cursor(field);
        let shown = window(text, cursor, room, start);
        let selection = form.selection(field);
        spans.extend(caret_spans(
            text,
            &shown,
            (cursor, selection.as_ref()),
            style,
            theme,
        ));
        return (Line::from(spans), shown);
    }
    if field == ChannelField::Title && text.is_empty() && !form.is_edit() {
        spans.push(Span::styled(
            truncate(form.text(ChannelField::Slug), room),
            muted,
        ));
        return (Line::from(spans), 0..0);
    }
    let shown = window(text, 0, room, 0);
    spans.extend(shown_spans(text, &shown, None, style, theme));
    (Line::from(spans), shown)
}

/// The choice `name` of chooser `field`, `‹ name ›`; the arrows are lit
/// while the chooser has the cursor.
fn chooser_line(
    form: &ChannelForm,
    field: ChannelField,
    name: &str,
    theme: &Theme,
    width: usize,
) -> Line<'static> {
    let arrow_color = if form.focus() == field {
        theme.colors.primary
    } else {
        theme.colors.muted
    };
    let arrow = Style::default().fg(arrow_color);
    let room = width.saturating_sub(INDENT.len() + display_width("‹  ›"));
    Line::from(vec![
        Span::raw(INDENT),
        Span::styled("‹ ", arrow),
        Span::styled(
            truncate(name, room),
            Style::default().fg(theme.colors.foreground),
        ),
        Span::styled(" ›", arrow),
    ])
}

/// The chosen project's folder, muted, when it is known. "New project"
/// says to press Enter until a folder is picked, and then shows that
/// folder while the project is being listed. The line is blank for
/// "None", so the box keeps its height as projects are chosen.
fn project_folder_line(form: &ChannelForm, theme: &Theme, width: usize) -> Line<'static> {
    if form.is_new_project() {
        let pending = form
            .pending_folder()
            .map(|folder| folder.display().to_string());
        let detail = pending.as_deref().unwrap_or(NEW_PROJECT_HINT);
        return detail_line(detail, theme.colors.muted, width);
    }
    match form.project().filter(|project| !project.folder.is_empty()) {
        Some(project) => detail_line(&project.folder, theme.colors.muted, width),
        None => Line::default(),
    }
}

/// Under where agents run, muted: what it means for the members the
/// channel starts; in the error color while the cloud lacks a project.
fn placement_detail_line(form: &ChannelForm, theme: &Theme, width: usize) -> Line<'static> {
    if form.cloud_without_project() {
        return detail_line(CLOUD_NEEDS_PROJECT, theme.colors.error, width);
    }
    let detail = match form.placement() {
        PlacementView::Local => "New members run on this computer",
        PlacementView::Cloud => "Each new member runs on a cloud machine of its own",
    };
    detail_line(detail, theme.colors.muted, width)
}

/// `detail` indented under a field's value, cut to `width`.
fn detail_line(detail: &str, color: Color, width: usize) -> Line<'static> {
    let room = width.saturating_sub(INDENT.len());
    Line::from(vec![
        Span::raw(INDENT),
        Span::styled(truncate(detail, room), Style::default().fg(color)),
    ])
}
