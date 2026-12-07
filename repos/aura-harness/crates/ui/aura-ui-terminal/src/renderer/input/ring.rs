//! How full the context window of the agent on screen is, as a ring that
//! fills with it and the share, `◔ 25%`. The footer's right end draws it
//! ([`super::super::context_indicator`]). The pointer on
//! it opens the card of what fills the context (`context_popup`), and a
//! click the CONTEXT panel.
//!
//! On one model the share is of that model's window, so it is right as
//! soon as the model is picked; with no window known the ring gives way
//! to the tokens alone, `50.0k`. Under `gate` it is left out, since each
//! turn may run on a model with a different window. A front end that
//! draws the ring itself leaves the cells blank
//! ([`crate::App::set_host_rings`]).

use crate::app::format::format_tokens;
use crate::app::hud::context_usage::ring;
use crate::app::{padded_button, HoverTarget};
use crate::renderer::text::display_width;
use crate::zui_look::cell_lines;
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::Span,
    Frame,
};

/// What the ring shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::renderer) struct Indicator {
    /// Tokens in the context now
    tokens: u64,
    /// How full the window is, when it is known
    percent: Option<u64>,
}

impl Indicator {
    /// Tokens in the context now.
    pub(in crate::renderer) const fn tokens(self) -> u64 {
        self.tokens
    }

    /// How full the window is, when it is known.
    pub(in crate::renderer) const fn percent(self) -> Option<u64> {
        self.percent
    }

    /// What the ring shows for the agent on screen: `None` before its
    /// context has a count, under `gate`, and with no agent on screen.
    pub(in crate::renderer) fn of(app: &App) -> Option<Self> {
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

    /// `◔ 25%`, or `50.0k` with no window known.
    fn text(self) -> String {
        match self.percent {
            Some(percent) => format!("{} {percent}%", ring(percent)),
            None => format_tokens(self.tokens),
        }
    }

    /// Columns the ring and its share take.
    pub(in crate::renderer) fn width(self) -> u16 {
        u16::try_from(display_width(&self.text())).unwrap_or(u16::MAX)
    }

    /// `muted`, until the window is full enough to warn.
    pub(in crate::renderer) fn color(self, theme: &Theme) -> Color {
        alarm_color(self.percent, theme).unwrap_or(theme.colors.muted)
    }
}

/// The colour a window `percent` full warns in: `warning` from 75% and
/// `error` from 90%.
const fn alarm_color(percent: Option<u64>, theme: &Theme) -> Option<Color> {
    match percent {
        Some(90..) => Some(theme.colors.error),
        Some(75..) => Some(theme.colors.warning),
        _ => None,
    }
}

/// Draw the ring and its share into `area`, lit while the pointer is on
/// them as the buttons are: `area` and a column either side, as the
/// placement switch. `area` is the cells [`Indicator::width`] asked for.
pub(in crate::renderer) fn render_ring(
    frame: &mut Frame,
    area: Rect,
    indicator: Indicator,
    app: &App,
    theme: &Theme,
) {
    let style = Style::default().fg(indicator.color(theme));
    if app.hover() == Some(HoverTarget::ContextRing) {
        let fill = Style::default().bg(theme.colors.surface_hover);
        cell_lines::ground(frame.buffer_mut(), padded_button(area), fill);
    }
    // The quarter glyph. A front end that draws the ring itself leaves
    // these cells blank and paints the exact share over them.
    let text = indicator.text();
    let shown = Span::styled(text, style);
    aura_ui_widgets::zui_look::cell_lines::paragraph(frame.buffer_mut(), area, shown, (0, false));
}
