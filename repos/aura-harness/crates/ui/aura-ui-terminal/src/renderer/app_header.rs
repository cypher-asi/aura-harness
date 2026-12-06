//! The app's own header bar across the top: the title at the left and
//! the hamburger button that shows or hides the right column at the
//! right. The model, its thinking level and the serving account's slug
//! are the status line's, under the input (`hud`), and nowhere else.

use super::*;
use crate::components::{Button, ButtonContent};
use crate::design::ButtonSize;

/// The hamburger button that shows or hides the right column, lit while
/// `hovered`: a small button, its padding the blank before the title's
/// room ends and the blank after its glyph against the header's end. A
/// front end that draws the chrome leaves the cells blank and draws its
/// own.
fn side_toggle(hovered: bool) -> Button {
    Button::new(ButtonContent::Icon(crate::Icon::Menu), ButtonSize::Small).with_hover(hovered)
}

/// Render the header bar: the title on the left and the hamburger button
/// that shows or hides the right column on the right.
pub(super) fn render_header(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let button = side_toggle(app.hover() == Some(crate::app::HoverTarget::SideToggle));
    let width = u16::try_from(button.width()).unwrap_or(u16::MAX);
    let toggle = (area.width >= 40 && area.height > 0)
        .then(|| Rect::new(area.right() - width, area.y, width, 1));
    app.set_side_toggle_area(toggle);
    let mut scene = chrome::Scene::new(area, theme);
    if let Some(cell) = toggle {
        if !app.host_chrome() {
            let span = button.span(theme, app.host_icons(), Style::default());
            scene.lines(cell, &[Line::from(span)]);
        }
    }
    let title_area = Rect {
        width: area
            .width
            .saturating_sub(toggle.map_or(0, |cell| cell.width)),
        ..area
    };
    let title = Line::from(vec![
        Span::styled("AURA", Style::default().fg(theme.colors.foreground)),
        Span::styled(" CLI", Style::default().fg(theme.colors.muted)),
    ]);
    scene.lines(title_area, &[title]);
    scene.draw(frame.buffer_mut());
}
