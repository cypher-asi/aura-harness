//! The context ring at the bottom right of the chat text: how full the
//! window of the agent on screen is, in the blank margin beside the text
//! when that margin is wide enough, otherwise over the text's own
//! bottom-right cells. A click opens the CONTEXT panel. The pointer on it
//! opens the card above it (`context_popup`), unless a front end draws
//! the ring and the card itself, in which case these cells stay blank.

use super::input::{render_ring, Indicator};
use super::modals::cell;
use crate::app::format::format_tokens;
use crate::app::hud::context_usage::{ContextPart, ContextSource, ContextUsage};
use crate::app::{ContextIndicator, ContextShare, HoverTarget};
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    Frame,
};

/// Columns kept clear between the text and the ring when the margin has
/// room for them.
const GAP: u16 = 1;

/// Put the ring at the bottom right of the chat `text`, inside `body`.
/// Nothing is drawn before the context has a count, under `gate`, or with
/// no agent on screen.
pub(super) fn place(frame: &mut Frame, app: &mut App, theme: &Theme, body: Rect, text: Rect) {
    let Some(indicator) = Indicator::of(app) else {
        return;
    };
    let Some(area) = anchor(body, text, indicator.width()) else {
        return;
    };
    if app.host_rings() {
        clear(frame, area);
    } else {
        render_ring(frame, area, indicator, app, theme);
    }
    let usage = app.context_usage();
    app.set_context_ring_area(Some(area));
    app.set_context_indicator(Some(snapshot(area, &indicator, usage.as_ref(), app, theme)));
}

/// Where `width` columns go: the bottom row, right-aligned in the margin
/// beside `text` when it leaves a column between them, otherwise the
/// bottom-right cells of `text` itself. `None` when neither holds them.
fn anchor(body: Rect, text: Rect, width: u16) -> Option<Rect> {
    if text.height == 0 || width == 0 || text.width == 0 {
        return None;
    }
    let y = text.bottom().saturating_sub(1);
    let gutter = body.right().saturating_sub(text.right());
    if gutter >= width.saturating_add(GAP) {
        return Some(Rect {
            x: body.right().saturating_sub(width),
            y,
            width,
            height: 1,
        });
    }
    (text.width >= width).then(|| Rect {
        x: text.right().saturating_sub(width),
        y,
        width,
        height: 1,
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
fn snapshot(
    area: Rect,
    indicator: &Indicator,
    usage: Option<&ContextUsage>,
    app: &App,
    theme: &Theme,
) -> ContextIndicator {
    let color = rgba(indicator.color(theme));
    let (share, summary_left, summary_right, parts) = match usage {
        Some(usage) => {
            let (share, left, right) = summaries(usage);
            let parts = usage
                .parts
                .iter()
                .copied()
                .filter(|&(_, tokens)| tokens > 0)
                .map(|(part, tokens)| share_of(part, tokens, theme))
                .collect();
            (share, left, right, parts)
        }
        None => (
            indicator_share(indicator),
            String::new(),
            String::new(),
            Vec::new(),
        ),
    };
    ContextIndicator {
        area,
        percent: indicator
            .percent()
            .and_then(|percent| u8::try_from(percent).ok()),
        color,
        share,
        summary_left,
        summary_right,
        parts,
        hovered: app.hover() == Some(HoverTarget::ContextRing) && app.modal().is_none(),
    }
}

/// `25%`, `25% full` and `50.0k / 200k tokens`. Without a window the share
/// and the right-hand summary are the tokens alone.
fn summaries(usage: &ContextUsage) -> (String, String, String) {
    let estimate = match usage.source {
        ContextSource::Reported => "",
        ContextSource::Estimated => "~",
    };
    let used = format!("{estimate}{}", format_tokens(usage.used));
    let Some((percent, window)) = usage.percent().zip(usage.window) else {
        return (used.clone(), String::new(), format!("{used} tokens"));
    };
    (
        format!("{percent}%"),
        format!("{percent}% full"),
        format!("{used} / {} tokens", format_tokens(window)),
    )
}

/// The share beside the ring when the parts are not known yet.
fn indicator_share(indicator: &Indicator) -> String {
    match indicator.percent() {
        Some(percent) => format!("{percent}%"),
        None => format_tokens(indicator.tokens()),
    }
}

fn share_of(part: ContextPart, tokens: u64, theme: &Theme) -> ContextShare {
    let (glyph, color) = cell(part, theme);
    ContextShare {
        label: part.label(),
        tokens: format_tokens(tokens),
        weight: tokens,
        color: shaded(rgba(color), rgba(theme.colors.background), glyph),
        row: part != ContextPart::Free,
    }
}

/// `color` taken toward `ground` as far as `glyph` is a lighter shade
/// than `█`, so parts of one colour that the bar tells apart by glyph
/// differ on the ring too.
fn shaded(color: [u8; 4], ground: [u8; 4], glyph: &str) -> [u8; 4] {
    let keep: u16 = match glyph {
        "▓" => 70,
        "▒" => 45,
        _ => 100,
    };
    let mix = |at: usize| {
        let mixed = (u16::from(color[at]) * keep + u16::from(ground[at]) * (100 - keep)) / 100;
        u8::try_from(mixed).unwrap_or(u8::MAX)
    };
    [mix(0), mix(1), mix(2), color[3]]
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
    fn the_ring_prefers_the_margin_and_falls_back_onto_the_text() {
        let body = Rect::new(0, 0, 80, 20);
        let text = Rect::new(8, 0, 63, 20);
        assert_eq!(anchor(body, text, 5), Some(Rect::new(75, 19, 5, 1)));

        let tight = Rect::new(0, 0, 30, 10);
        let text = Rect::new(3, 0, 23, 10);
        assert_eq!(
            anchor(tight, text, 5),
            Some(Rect::new(21, 9, 5, 1)),
            "the margin is narrower than the ring"
        );
        assert_eq!(
            anchor(Rect::new(0, 0, 4, 2), Rect::new(0, 0, 4, 2), 5),
            None
        );
    }

    #[test]
    fn no_two_parts_look_alike_in_the_bar_or_on_the_ring() {
        let theme = Theme::cyber();
        let mut bar: Vec<(&str, Color)> = Vec::new();
        let mut ring: Vec<[u8; 4]> = Vec::new();
        for part in ContextPart::ALL {
            let look = cell(part, &theme);
            let color = share_of(part, 1, &theme).color;
            assert!(
                !bar.contains(&look),
                "{part:?} looks like another in the bar"
            );
            assert!(
                !ring.contains(&color),
                "{part:?} looks like another on the ring"
            );
            bar.push(look);
            ring.push(color);
        }
    }
}
