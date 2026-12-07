//! Image thumbnails: under the messages they were sent with, and in a
//! strip over the bottom of the chat while they wait in the input. Each
//! one opens full size when clicked.

use super::text::display_width;
use crate::app::image_preview::ImagePreview;
use crate::app::{HoverTarget, ImageHit};
use crate::components::Message;
use crate::events::AttachmentKind;
use crate::{App, Theme};
use aura_ui_widgets::themes::BorderStyle;
use aura_ui_widgets::zui_look::cell_lines;
use aura_ui_widgets::zui_look::frame::{self as zui_frame, BoxLook, Outline};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    Frame,
};
use std::sync::Arc;

/// Blank columns between two thumbnails.
const GAP: usize = 2;

/// Where one thumbnail landed in [`tile`]'s lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Tile {
    /// First line, counted from the first returned line
    pub line: usize,
    /// Lines it takes, its caption included
    pub rows: usize,
    /// First column
    pub x: usize,
    /// Columns it takes
    pub width: usize,
}

/// `images` side by side from column `indent`, each over its caption,
/// wrapping to another row of thumbnails when `width` runs out.
pub(super) fn tile(
    images: &[(String, &Arc<ImagePreview>)],
    indent: usize,
    width: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Vec<Tile>) {
    let caption_style = Style::default().fg(theme.colors.muted);
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut tiles = Vec::with_capacity(images.len());
    let mut rest = images;
    while !rest.is_empty() {
        // As many as fit on this row, at least one.
        let mut x = indent;
        let mut row = Vec::new();
        for (caption, preview) in rest {
            let w = usize::from(preview.thumbnail_width()).max(display_width(caption));
            if !row.is_empty() && x + w > width {
                break;
            }
            row.push((caption, preview, x, w));
            x += w + GAP;
        }
        rest = &rest[row.len()..];
        let thumb_rows = row
            .iter()
            .map(|(_, p, _, _)| p.thumbnail().len())
            .max()
            .unwrap_or(0);
        let top = lines.len();
        for r in 0..=thumb_rows {
            let mut spans = vec![Span::raw(" ".repeat(indent))];
            for (i, (caption, preview, _, w)) in row.iter().enumerate() {
                if i > 0 {
                    spans.push(Span::raw(" ".repeat(GAP)));
                }
                let used = if r == thumb_rows {
                    spans.push(Span::styled((*caption).clone(), caption_style));
                    display_width(caption)
                } else if let Some(line) = preview.thumbnail().get(r) {
                    spans.extend(line.spans.iter().cloned());
                    line.width()
                } else {
                    0
                };
                spans.push(Span::raw(" ".repeat(w.saturating_sub(used))));
            }
            lines.push(Line::from(spans));
        }
        tiles.extend(row.iter().map(|&(_, _, x, w)| Tile {
            line: top,
            rows: thumb_rows + 1,
            x,
            width: w,
        }));
    }
    (lines, tiles)
}

/// The chips of the files sent with `message`, one a line under its
/// text: `▸ [file 1] report.pdf · 120 KB`.
pub(in crate::renderer) fn message_file_lines(
    message: &Message,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let style = Style::default().fg(theme.colors.muted);
    message
        .files()
        .iter()
        .map(|chip| Line::from(Span::styled(format!("  \u{25b8} {chip}"), style)))
        .collect()
}

/// Thumbnails of the images sent with `message`, under its text after
/// the `> ` prompt, and where each was drawn.
pub(super) fn message_image_lines(
    message: &Message,
    width: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Vec<ImageHit>) {
    let images: Vec<(String, &Arc<ImagePreview>)> = message
        .images()
        .iter()
        .enumerate()
        .map(|(i, p)| (format!("image {}", i + 1), p))
        .collect();
    let (lines, tiles) = tile(&images, 2, width, theme);
    let hits = tiles
        .into_iter()
        .enumerate()
        .map(|(index, t)| ImageHit {
            line: t.line,
            rows: t.rows,
            x: u16::try_from(t.x).unwrap_or(u16::MAX),
            width: u16::try_from(t.width).unwrap_or(u16::MAX),
            message: message.version().0,
            index,
        })
        .collect();
    (lines, hits)
}

/// Underline the caption, the last row, of a hovered thumbnail at `area`.
pub(super) fn highlight_caption(buffer: &mut Buffer, area: Rect, theme: &Theme) {
    if area.height == 0 {
        return;
    }
    let caption = Rect {
        y: area.y + area.height - 1,
        height: 1,
        ..area
    }
    .intersection(buffer.area);
    cell_lines::ground(
        buffer,
        caption,
        Style::default()
            .fg(theme.colors.primary)
            .add_modifier(Modifier::UNDERLINED),
    );
}

/// What takes an attachment off the input when clicked.
const REMOVE: &str = "\u{2715}";

/// The ATTACHED box over `area`, covering what was under it, with
/// `lines` inside it at `inner`.
fn draw_attached_box(
    buf: &mut ratatui::buffer::Buffer,
    (area, inner): (Rect, Rect),
    lines: Vec<Line<'static>>,
    theme: &Theme,
) {
    let look = BoxLook {
        outline: Some(Outline::of(BorderStyle::Plain, theme.colors.muted)),
        covers: true,
    };
    zui_frame::draw_box(buf, area, look, &[]);
    let title = Rect {
        x: area.x + 1,
        width: area.width.saturating_sub(2),
        height: 1,
        ..area
    };
    cell_lines::paragraph(buf, title, Line::from(" ATTACHED "), (0, false));
    cell_lines::paragraph(buf, inner, lines, (0, false));
}

/// The images and files waiting in the input, over the bottom of the chat
/// panel `chat`: the images as thumbnails, the files as chips, each with
/// a remove button. Records where each went for clicks.
pub(super) fn render_pending_images(frame: &mut Frame, chat: Rect, app: &mut App, theme: &Theme) {
    let previews = app.pending_previews();
    let files = app.pending_file_chips();
    let nothing = previews.is_empty() && files.is_empty();
    if nothing || app.detail_view().is_some() || chat.width < 8 || chat.height < 4 {
        forget_strip(app);
        return;
    }
    let inner_width = usize::from(chat.width.saturating_sub(2));
    let images: Vec<(String, &Arc<ImagePreview>)> = previews
        .iter()
        .map(|(label, p)| (format!("[image {label}] {REMOVE}"), p))
        .collect();
    let (mut lines, tiles) = tile(&images, 1, inner_width, theme);
    let files_top = lines.len();
    lines.extend(
        files
            .iter()
            .map(|(_, _, caption)| file_line(caption, theme)),
    );
    let height = u16::try_from(lines.len())
        .unwrap_or(u16::MAX)
        .saturating_add(2)
        .min(chat.height);
    let area = Rect {
        y: chat.bottom() - height,
        height,
        ..chat
    };
    let inner = Rect {
        x: area.x + 1,
        y: area.y + 1,
        width: area.width - 2,
        height: height.saturating_sub(2),
    };
    draw_attached_box(frame.buffer_mut(), (area, inner), lines, theme);

    let removes = remove_areas(inner, &tiles, &previews, (files_top, &files));
    light_hovered_remove(frame.buffer_mut(), app, &removes, theme);
    let areas = pending_image_areas(frame, inner, app, &tiles, &previews, theme);
    if app.host_chat() {
        let thumbs = hand_over_thumbs(frame.buffer_mut(), inner, &tiles, &previews);
        app.set_pending_thumbs(thumbs);
    }
    app.set_pending_image_areas(areas);
    app.set_pending_remove_areas(removes);
    app.set_attached_strip(Some(area));
}

/// Note that no strip was drawn this frame, nor anything in it.
fn forget_strip(app: &mut App) {
    app.set_pending_image_areas(Vec::new());
    app.set_pending_remove_areas(Vec::new());
    app.set_attached_strip(None);
}

/// Light the remove button under the pointer as the input's `+` is lit.
fn light_hovered_remove(
    buffer: &mut Buffer,
    app: &App,
    removes: &[(Rect, AttachmentKind, usize)],
    theme: &Theme,
) {
    let Some(HoverTarget::RemoveAttachment(kind, label)) = app.hover() else {
        return;
    };
    let hovered = removes.iter().find(|(_, k, l)| (*k, *l) == (kind, label));
    if let Some((area, _, _)) = hovered {
        let style = Style::default()
            .fg(theme.colors.error)
            .bg(theme.colors.surface_hover);
        cell_lines::ground(buffer, *area, style);
    }
}

/// The line of a file waiting in the input: its chip and remove button.
fn file_line(caption: &str, theme: &Theme) -> Line<'static> {
    let muted = Style::default().fg(theme.colors.muted);
    Line::from(vec![
        Span::raw(" "),
        Span::styled(caption.to_string(), muted),
        Span::raw("  "),
        Span::styled(REMOVE, muted),
    ])
}

/// Where the remove buttons went inside `inner`: on each thumbnail's
/// caption, after its chip, and at the end of each file's line from
/// `files_top`.
fn remove_areas(
    inner: Rect,
    tiles: &[Tile],
    previews: &[(usize, Arc<ImagePreview>)],
    (files_top, files): (usize, &[(AttachmentKind, usize, String)]),
) -> Vec<(Rect, AttachmentKind, usize)> {
    let cell = |x: usize, line: usize| {
        Rect {
            x: inner.x + u16::try_from(x).unwrap_or(u16::MAX),
            y: inner.y + u16::try_from(line).unwrap_or(u16::MAX),
            width: 1,
            height: 1,
        }
        .intersection(inner)
    };
    let images = tiles.iter().zip(previews).map(|(t, (label, _))| {
        let x = t.x + display_width(&format!("[image {label}] "));
        (cell(x, t.line + t.rows - 1), AttachmentKind::Image, *label)
    });
    let files = files.iter().enumerate().map(|(i, (kind, label, caption))| {
        let x = 1 + display_width(caption) + 2;
        (cell(x, files_top + i), *kind, *label)
    });
    images
        .chain(files)
        .filter(|(area, _, _)| !area.is_empty())
        .collect()
}

/// Where each pending image's thumbnail went inside `inner`, lighting the
/// caption of the one under the pointer.
fn pending_image_areas(
    frame: &mut Frame,
    inner: Rect,
    app: &App,
    tiles: &[Tile],
    previews: &[(usize, Arc<ImagePreview>)],
    theme: &Theme,
) -> Vec<(Rect, usize)> {
    let hovered = match app.hover() {
        Some(HoverTarget::PendingImage(label)) => Some(label),
        _ => None,
    };
    let mut areas = Vec::with_capacity(tiles.len());
    for (t, (label, _)) in tiles.iter().zip(previews) {
        let rect = Rect {
            x: inner.x + u16::try_from(t.x).unwrap_or(u16::MAX),
            y: inner.y + u16::try_from(t.line).unwrap_or(u16::MAX),
            width: u16::try_from(t.width).unwrap_or(u16::MAX),
            height: u16::try_from(t.rows).unwrap_or(u16::MAX),
        }
        .intersection(inner);
        if rect.is_empty() {
            continue;
        }
        if hovered == Some(*label) {
            highlight_caption(frame.buffer_mut(), rect, theme);
        }
        areas.push((rect, *label));
    }
    areas
}

/// Leave each pending image's thumbnail cells in `inner` blank and say
/// where they were, for a front end that draws the images itself; the
/// captions and remove buttons stay in the cells.
fn hand_over_thumbs(
    buffer: &mut Buffer,
    inner: Rect,
    tiles: &[Tile],
    previews: &[(usize, Arc<ImagePreview>)],
) -> Vec<crate::view::chat::PendingThumb> {
    let mut thumbs = Vec::with_capacity(tiles.len());
    for (t, (_, preview)) in tiles.iter().zip(previews) {
        let cells = Rect {
            x: inner.x + u16::try_from(t.x).unwrap_or(u16::MAX),
            y: inner.y + u16::try_from(t.line).unwrap_or(u16::MAX),
            width: preview.thumbnail_width(),
            height: u16::try_from(t.rows.saturating_sub(1)).unwrap_or(u16::MAX),
        }
        .intersection(inner);
        if cells.is_empty() {
            continue;
        }
        cell_lines::host(buffer, cells);
        thumbs.push(crate::view::chat::PendingThumb {
            cells,
            image: Arc::clone(preview),
        });
    }
    thumbs
}
