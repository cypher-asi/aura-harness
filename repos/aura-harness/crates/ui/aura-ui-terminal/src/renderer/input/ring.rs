//! The context ring at the right end of the input box's first row: how
//! full the context window of the agent on screen is, as a ring that
//! fills with it and the share, `◔ 25%`, left of the stop button while a
//! turn runs. The pointer on it opens the card of what fills the context
//! (`context_popup`), and a click the CONTEXT panel.
//!
//! On one model the share is of that model's window, so it is right as
//! soon as the model is picked; with no window known the ring gives way
//! to the tokens alone, `50.0k`. Under `gate` it is left out, since each
//! turn may run on a model with a different window. A front end that
//! draws rings itself gets the exact share instead of the quarter glyph
//! ([`crate::App::set_host_rings`]).

use crate::app::format::format_tokens;
use crate::app::hud::context_usage::ring_symbol;
use crate::app::HoverTarget;
use crate::renderer::text::display_width;
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::Span,
    widgets::Paragraph,
    Frame,
};

/// What the ring shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Indicator {
    /// Tokens in the context now
    tokens: u64,
    /// How full the window is, when it is known
    percent: Option<u64>,
}

impl Indicator {
    /// What the ring shows for the agent on screen: `None` before its
    /// context has a count, under `gate`, and with no agent on screen.
    pub(super) fn of(app: &App) -> Option<Self> {
        if app.current_model() == "gate" || app.no_agent_on_screen() {
            return None;
        }
        let stats = &app.hud().stats;
        if stats.context_tokens == 0 {
            return None;
        }
        let window = app.current_model_option().and_then(|m| m.context_window);
        Some(Self {
            tokens: stats.context_tokens,
            percent: stats.context_percent_in(window.or(stats.context_limit)),
        })
    }

    /// `◔ 25%`, or `50.0k` with no window known. The ring is the
    /// character standing for the exact share when `hosted`.
    fn text(self, hosted: bool) -> String {
        match self.percent {
            Some(percent) => format!("{} {percent}%", ring_symbol(percent, hosted)),
            None => format_tokens(self.tokens),
        }
    }

    /// Columns the ring and its share take.
    pub(super) fn width(self) -> u16 {
        u16::try_from(display_width(&self.text(false))).unwrap_or(u16::MAX)
    }

    /// `muted`, until the window is full enough to warn.
    fn color(self, theme: &Theme) -> Color {
        alarm_color(self.percent, theme).unwrap_or(theme.colors.muted)
    }
}

/// The colour a window `percent` full warns in: `warning` from 75% and
/// `error` from 90%.
pub(in crate::renderer) const fn alarm_color(percent: Option<u64>, theme: &Theme) -> Option<Color> {
    match percent {
        Some(90..) => Some(theme.colors.error),
        Some(75..) => Some(theme.colors.warning),
        _ => None,
    }
}

/// Draw the ring and its share at column `x` on the box's first row and
/// return its cells, lit while the pointer is on them as the buttons are.
pub(super) fn render_ring(
    frame: &mut Frame,
    (x, indicator): (u16, Indicator),
    inner: Rect,
    app: &App,
    theme: &Theme,
) -> Rect {
    let cells = Rect {
        x,
        y: inner.y,
        width: indicator.width().min(inner.right().saturating_sub(x)),
        height: 1,
    };
    let style = Style::default().fg(indicator.color(theme));
    let style = if app.hover() == Some(HoverTarget::ContextRing) {
        style.bg(theme.colors.surface_hover)
    } else {
        style
    };
    let text = indicator.text(app.host_rings());
    frame.render_widget(Paragraph::new(Span::styled(text, style)), cells);
    cells
}
