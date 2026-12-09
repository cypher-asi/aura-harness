//! Cell goldens of the primitives: every button content in every size
//! and state, copy buttons, status dots and icon views, written hosted
//! and not, on a plain row and on a filled one, in each theme. Recorded
//! before batch 5c of the zui migration (`repos/zui/docs/migration.md`), so
//! the primitives' looks taken from zui rules must give the same cells,
//! button marks included.

use super::chrome_goldens::check_in;
use crate::components::{Button, ButtonContent, CopyButton, CopyVariant, IconView, StatusDot};
use crate::design::{ButtonSize, IconSize};
use crate::{Icon, Theme};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

const WIDTH: u16 = 72;

fn contents() -> Vec<ButtonContent> {
    vec![
        ButtonContent::Icon(Icon::Copy),
        ButtonContent::Label("Send".to_string()),
        ButtonContent::IconLabel(Icon::Plug, "New".to_string()),
        ButtonContent::Mark("←", None),
        ButtonContent::Mark("←", Some("Back".to_string())),
    ]
}

/// Every button of `content`: each size, at rest, lit, done and both,
/// centred in no room and in a wide one.
fn buttons(content: &ButtonContent) -> Vec<Button> {
    let mut out = Vec::new();
    for size in [ButtonSize::Square, ButtonSize::Small, ButtonSize::Large] {
        for (hovered, done) in [(false, false), (true, false), (false, true), (true, true)] {
            for room in [0, 9] {
                out.push(
                    Button::new(content.clone(), size)
                        .with_hover(hovered)
                        .with_done(done)
                        .with_content_width(room),
                );
            }
        }
    }
    out
}

/// The rows of every primitive on `fill`, `hosted` or not.
fn rows(theme: &Theme, hosted: bool, fill: Style) -> Vec<Line<'static>> {
    let mut rows = Vec::new();
    for content in contents() {
        let spans: Vec<Span<'static>> = buttons(&content)
            .iter()
            .flat_map(|button| [button.span(theme, hosted, fill), Span::styled("|", fill)])
            .collect();
        for chunk in spans.chunks(8) {
            rows.push(Line::from(chunk.to_vec()));
        }
    }
    let mut copies = Vec::new();
    for variant in [CopyVariant::Labeled, CopyVariant::IconOnly] {
        for size in [ButtonSize::Small, ButtonSize::Large] {
            for (copied, hovered) in [(false, false), (true, false), (false, true)] {
                let copy = CopyButton::new(variant, size)
                    .with_copied(copied)
                    .with_hover(hovered);
                copies.push(copy.span(theme, hosted, fill));
            }
        }
    }
    rows.extend(copies.chunks(6).map(|chunk| Line::from(chunk.to_vec())));
    let dots = [
        StatusDot::Ok,
        StatusDot::Busy,
        StatusDot::Waiting,
        StatusDot::Failed,
        StatusDot::Off,
    ];
    rows.push(Line::from(
        dots.iter().map(|dot| dot.span(theme)).collect::<Vec<_>>(),
    ));
    let icons: Vec<Span<'static>> = [IconSize::Small, IconSize::Large]
        .iter()
        .flat_map(|size| {
            [Icon::Copy, Icon::Plug, Icon::Checkmark]
                .map(|icon| IconView::new(icon, *size, theme.colors.muted).span(hosted, fill))
        })
        .chain([
            IconView::chevron(true, theme.colors.muted).span(hosted, fill),
            IconView::chevron(false, theme.colors.muted).span(hosted, fill),
        ])
        .collect();
    rows.push(Line::from(icons));
    rows
}

/// The rows of every primitive, drawn into a buffer as a list draws its
/// rows.
fn draw(theme: &Theme, hosted: bool, fill: Style) -> Buffer {
    let rows = rows(theme, hosted, fill);
    let height = u16::try_from(rows.len()).unwrap_or(u16::MAX);
    let mut buf = Buffer::empty(Rect::new(0, 0, WIDTH, height));
    for (y, row) in (0..height).zip(&rows) {
        buf.set_line(0, y, row, WIDTH);
    }
    buf
}

#[test]
fn every_primitive_in_every_state_and_theme() {
    for (name, theme) in [("cyber", Theme::cyber()), ("day", Theme::day())] {
        let filled = Style::default().bg(theme.colors.surface);
        for (ground, fill) in [("plain", Style::default()), ("filled", filled)] {
            for (host, hosted) in [("cells", false), ("hosted", true)] {
                let buf = draw(&theme, hosted, fill);
                check_in("primitives", &format!("{name}_{ground}_{host}"), &buf);
            }
        }
    }
    let red = Style::default().bg(Color::Red);
    check_in("primitives", "on_red", &draw(&Theme::cyber(), true, red));
}
