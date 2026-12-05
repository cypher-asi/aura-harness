//! The context ring at the right end of the footer, past the placement
//! switch: how full the window of the agent on screen is. A click opens
//! the CONTEXT panel. The pointer on it opens the card above it
//! (`context_popup`). A front end that draws the ring itself gets these
//! cells blank and [`ContextIndicator`] to paint over them.
//!
//! ```text
//! qwen3:4b · auto · 2 calls      ● Ready  💻 local  ◔ 25%
//! ```

use super::input::{render_ring, Indicator};
use crate::app::format::format_tokens;
use crate::app::hud::context_usage::{ContextSource, ContextUsage};
use crate::app::{ContextIndicator, HoverTarget};
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    Frame,
};

/// Columns kept between the placement switch and the ring.
const GAP: u16 = 2;

/// Fewest columns the ring leaves the rest of the footer; a narrower
/// footer goes without it.
const MIN_REST: u16 = 8;

/// Put the ring at the right end of the `footer` row and return the row
/// left of it and its gap, for the status and the switch. Nothing is
/// drawn before the context has a count, under `gate`, or with no agent
/// on screen.
pub(super) fn place(frame: &mut Frame, app: &mut App, theme: &Theme, footer: Rect) -> Rect {
    let Some(indicator) = Indicator::of(app) else {
        return footer;
    };
    let Some(area) = anchor(footer, indicator.width()) else {
        return footer;
    };
    if app.host_rings() {
        clear(frame, area);
    } else {
        render_ring(frame, area, indicator, app, theme);
    }
    app.set_context_ring_area(Some(area));
    app.set_context_indicator(Some(snapshot(area, &indicator, app, theme)));
    Rect {
        width: footer.width.saturating_sub(area.width + GAP),
        ..footer
    }
}

/// Where `width` columns go in the `footer` row: its right end, when that
/// leaves the gap and [`MIN_REST`] columns beside them.
fn anchor(footer: Rect, width: u16) -> Option<Rect> {
    let needed = width.saturating_add(GAP + MIN_REST);
    if footer.height == 0 || width == 0 || footer.width < needed {
        return None;
    }
    Some(Rect {
        x: footer.right() - width,
        width,
        height: 1,
        ..footer
    })
}

/// Blank `area`, so a front end can draw the ring over it.
fn clear(frame: &mut Frame, area: Rect) {
    for position in area.positions() {
        if let Some(cell) = frame.buffer_mut().cell_mut(position) {
            cell.set_symbol(" ").set_style(Style::reset());
        }
    }
}

/// What the front end draws for `indicator`.
fn snapshot(area: Rect, indicator: &Indicator, app: &App, theme: &Theme) -> ContextIndicator {
    ContextIndicator {
        area,
        percent: indicator
            .percent()
            .and_then(|percent| u8::try_from(percent).ok()),
        color: rgba(indicator.color(theme)),
        share: share(indicator, app.context_usage().as_ref()),
        hovered: app.hover() == Some(HoverTarget::ContextRing) && app.modal().is_none(),
    }
}

/// The share beside the ring: `25%`, or the tokens alone (`~50.0k` for
/// an estimate) without a window.
fn share(indicator: &Indicator, usage: Option<&ContextUsage>) -> String {
    let Some(usage) = usage else {
        return match indicator.percent() {
            Some(percent) => format!("{percent}%"),
            None => format_tokens(indicator.tokens()),
        };
    };
    if let Some((percent, _)) = usage.percent().zip(usage.window) {
        return format!("{percent}%");
    }
    let estimate = match usage.source {
        ContextSource::Reported => "",
        ContextSource::Estimated => "~",
    };
    format!("{estimate}{}", format_tokens(usage.used))
}

/// `color` as opaque RGBA. Named colours take the usual ANSI bytes.
fn rgba(color: Color) -> [u8; 4] {
    use Color::{
        Black, Blue, Cyan, DarkGray, Gray, Green, Indexed, LightBlue, LightCyan, LightGreen,
        LightMagenta, LightRed, LightYellow, Magenta, Red, Reset, Rgb, White, Yellow,
    };
    let (r, g, b) = match color {
        Rgb(r, g, b) => (r, g, b),
        Black => (0, 0, 0),
        Red => (205, 0, 0),
        Green => (0, 205, 0),
        Yellow => (205, 205, 0),
        Blue => (0, 0, 238),
        Magenta => (205, 0, 205),
        Cyan => (0, 205, 205),
        Gray | DarkGray => (128, 128, 128),
        LightRed => (255, 85, 85),
        LightGreen => (85, 255, 85),
        LightYellow => (255, 255, 85),
        LightBlue => (85, 85, 255),
        LightMagenta => (255, 85, 255),
        LightCyan => (85, 255, 255),
        White | Reset | Indexed(_) => (255, 255, 255),
    };
    [r, g, b, 255]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_ends_the_footer_and_gives_way_on_a_narrow_one() {
        let footer = |width, height| Rect::new(1, 29, width, height);
        assert_eq!(anchor(footer(80, 1), 5), Some(Rect::new(76, 29, 5, 1)));
        assert_eq!(
            anchor(footer(15, 1), 5),
            Some(Rect::new(11, 29, 5, 1)),
            "the gap and eight columns are left beside it"
        );
        assert_eq!(anchor(footer(14, 1), 5), None);
        assert_eq!(anchor(footer(80, 0), 5), None);
    }
}
