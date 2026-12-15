//! The image viewer: one image of the chat as large as the modal allows,
//! centered, with its place in the gallery and a close button on the top
//! border, and the arrows, its type and size on the bottom one.
//!
//! ```text
//! ┌ shot.png ────────────────────────────── 3 of 12 ─ ✕ ─┐
//! │                                                       │
//! │              (image, fitted and centered)             │
//! │                                                       │
//! └─────────────── ‹   PNG · 1.20 MiB   › ────────────────┘
//! ```
//!
//! The terminal draws the image as cells (or Kitty pixels over them).
//! With the chat hosted it draws nothing at all and hands the image, and
//! the whole screen, to the front end ([`App::hosted_image`]), which
//! shows the original at the screen's pixels over the app, dimmed.

use super::with_notice;
use crate::app::images::{Gallery, ViewerButton, ViewerButtons};
use crate::components::{truncate_record_info, Button, ButtonContent, Modal, ModalArea};
use crate::design::ButtonSize;
use crate::view::chat::{GalleryImage, HostedImage};
use crate::{App, Theme};
use aura_ui_widgets::zui_look::{cell_lines, lines as zui_lines};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    Frame,
};

/// Columns of the top border kept for the box's corner, the place and the
/// close button, past the title.
const TITLE_ROOM: usize = 24;

/// What a frame of the viewer needs of the gallery, taken before drawing.
struct Shown {
    image: GalleryImage,
    position: (usize, usize),
    hover: Option<ViewerButton>,
    previous: bool,
    next: bool,
}

impl Shown {
    fn of(gallery: &Gallery) -> Option<Self> {
        Some(Self {
            image: gallery.current()?.clone(),
            position: gallery.position(),
            hover: gallery.hover,
            previous: gallery.has_previous(),
            next: gallery.has_next(),
        })
    }
}

/// Draw the viewer over the screen, recording where its buttons and its
/// image went. With the chat hosted nothing is drawn on the grid: the
/// front end shows the image over the whole window, the app dimmed under
/// it, and closes it on a press off the image ([`hand_over`]).
pub(super) fn render(frame: &mut Frame, app: &mut App, theme: &Theme) -> Option<ModalArea> {
    let shown = Shown::of(app.gallery()?)?;
    let screen = frame.area();
    if app.host_chat() {
        hand_over(app, screen, shown);
        return None;
    }
    let (at, count) = shown.position;
    let title_width = usize::from(screen.width).saturating_sub(TITLE_ROOM).max(8);
    let mut modal = Modal::new(truncate_record_info(&shown.image.name, title_width), theme)
        .width(u16::MAX)
        .closable(app.modal_close_lit(), app.host_icons());
    if count > 1 {
        modal = modal.meta(format!("{} of {count}", at + 1));
    }
    let modal = with_notice(modal, app, theme);
    let room = modal.body_room(screen);
    let area = modal.render(frame.buffer_mut(), screen, &vec![Line::default(); room]);
    let (previous, next) = draw_bottom(frame.buffer_mut(), area.frame, &shown, app, theme);
    let gallery = app.gallery_mut()?;
    gallery.buttons.close = area.close;
    gallery.buttons.previous = previous;
    gallery.buttons.next = next;
    gallery.drawn = draw_image(frame.buffer_mut(), area.body, gallery, theme);
    Some(area)
}

/// Hand the image shown to the front end that draws it, with the whole
/// `screen` to draw it in. The grid under it is left as it is, the
/// conversation handed over too, so the front end dims it rather than
/// an emptied screen. The viewer has no buttons on the grid then.
fn hand_over(app: &mut App, screen: Rect, shown: Shown) {
    let Some(gallery) = app.gallery_mut() else {
        return;
    };
    gallery.buttons = ViewerButtons::default();
    gallery.hover = None;
    gallery.hosted = Some(HostedImage {
        body: screen,
        image: shown.image,
        position: shown.position,
    });
}

/// The arrows around the image's type and size, centered on the bottom
/// border of `frame`; the arrows' cells, none when there is one image.
fn draw_bottom(
    buf: &mut Buffer,
    frame: Rect,
    shown: &Shown,
    app: &App,
    theme: &Theme,
) -> (Option<Rect>, Option<Rect>) {
    let info = format!(" {} ", shown.image.info());
    let fill = Style::default().bg(theme.colors.background);
    let info = Span::styled(info, fill.fg(theme.colors.muted));
    let arrows = shown.position.1 > 1;
    let arrow = |mark: &'static str, button: ViewerButton, enabled: bool| {
        let lit = enabled && shown.hover == Some(button);
        let button =
            Button::new(ButtonContent::Mark(mark, None), ButtonSize::Small).with_hover(lit);
        let span = button.span(theme, app.host_icons(), fill);
        if enabled {
            span
        } else {
            // An end: the arrow is there, faint, and does nothing.
            let style = button.marked(fill.fg(theme.colors.faint));
            Span::styled(span.content, style)
        }
    };
    let mut spans = Vec::new();
    if arrows {
        spans.push(arrow("\u{2039}", ViewerButton::Previous, shown.previous));
    }
    spans.push(info);
    if arrows {
        spans.push(arrow("\u{203a}", ViewerButton::Next, shown.next));
    }
    let line = Line::from(spans);
    let width = u16::try_from(line.width()).unwrap_or(u16::MAX);
    if frame.height < 2 || width + 4 > frame.width {
        return (None, None);
    }
    let x = frame.x + (frame.width - width) / 2;
    let y = frame.bottom() - 1;
    zui_lines::draw(buf, Rect::new(x, y, width, 1), std::slice::from_ref(&line));
    if !arrows {
        return (None, None);
    }
    let first = u16::try_from(line.spans[0].width()).unwrap_or(0);
    let last = u16::try_from(line.spans[2].width()).unwrap_or(0);
    (
        Some(Rect::new(x, y, first, 1)),
        Some(Rect::new(x + width - last, y, last, 1)),
    )
}

/// The image shown, fitted to `body` and centered in it, as cells; the
/// cells it took. One that can't be read says so.
fn draw_image(buf: &mut Buffer, body: Rect, gallery: &mut Gallery, theme: &Theme) -> Option<Rect> {
    let Some(view) = gallery.decoded() else {
        let note = Line::from(Span::styled(
            "This image is not kept on this computer",
            Style::default().fg(theme.colors.muted),
        ));
        // In the middle as a centred line sits, the odd blank on its right.
        let width = u16::try_from(note.width()).unwrap_or(u16::MAX);
        let indent = body.width.saturating_sub(width) / 2;
        let middle = Rect {
            x: body.x + indent,
            y: body.y + body.height / 2,
            width: body.width - indent,
            height: body.height.min(1),
        };
        zui_lines::draw(buf, middle, std::slice::from_ref(&note));
        return None;
    };
    let lines = view.lines(body.width, body.height).to_vec();
    let width = lines.iter().map(Line::width).max().unwrap_or(0);
    let width = u16::try_from(width).unwrap_or(u16::MAX).min(body.width);
    let height = u16::try_from(lines.len())
        .unwrap_or(u16::MAX)
        .min(body.height);
    let centered = Rect {
        x: body.x + (body.width - width) / 2,
        y: body.y + (body.height - height) / 2,
        width,
        height,
    };
    cell_lines::paragraph(buf, centered, lines, (0, false));
    Some(centered)
}
