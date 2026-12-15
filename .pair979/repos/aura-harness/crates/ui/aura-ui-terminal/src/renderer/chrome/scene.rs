//! [`Scene`]: the terminal chrome's zui frame. A piece of chrome places
//! its nodes on the cells it worked out, and the scene renders them
//! against the chrome's theme ([`super::style`]) and paints the display
//! list into the frame's cells with the cell painter
//! (`aura_ui_widgets::zui_look::cells`).
//!
//! Colours go through one [`TermColors`]: the theme's roles and every
//! colour a node is tinted with paint back as the terminal colour they
//! were, so the cells come out exactly as the chrome drew them before.

use super::style;
use crate::Theme;
use aura_ui_widgets::zui_look::{cells, lines, TermColors};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::Line;
use zui::layout::MonoMeasure;
use zui::style::{TokenValue, Tokens};
use zui::Node;

/// The nodes of a piece of chrome, placed on the cells of its area.
pub(in crate::renderer) struct Scene {
    area: Rect,
    nodes: Vec<Node>,
    colors: TermColors,
    tokens: Tokens,
}

impl Scene {
    /// A scene over `area`, in the colours of `theme`.
    pub(in crate::renderer) fn new(area: Rect, theme: &Theme) -> Self {
        let mut colors = TermColors::default();
        let mut tokens = Tokens::new();
        for (token, color) in style::colors(theme) {
            tokens.set(token, TokenValue::Color(colors.color(color)));
        }
        Self {
            area,
            nodes: Vec::new(),
            colors,
            tokens,
        }
    }

    /// `self` with `token` in `color`: an accent a test picks.
    #[cfg(test)]
    pub(in crate::renderer) fn with_color(
        mut self,
        token: zui::style::Token,
        color: Color,
    ) -> Self {
        let color = self.colors.color(color);
        self.tokens.set(token, TokenValue::Color(color));
        self
    }

    /// The zui colour of `color`, for a node's tint.
    pub(in crate::renderer) fn color(&mut self, color: Color) -> zui::Color {
        self.colors.color(color)
    }

    /// Place `node` over the cells `at`, on the buffer.
    pub(in crate::renderer) fn place(&mut self, at: Rect, node: Node) {
        let placed = zui::Rect::new(
            f32::from(at.x) - f32::from(self.area.x),
            f32::from(at.y) - f32::from(self.area.y),
            f32::from(at.width),
            f32::from(at.height),
        );
        self.nodes.push(node.place(placed));
    }

    /// Place `lines`, one a row from the top of `at`, each a line of runs
    /// in its spans' looks.
    pub(in crate::renderer) fn lines(&mut self, at: Rect, shown: &[Line<'_>]) {
        for (line, y) in shown.iter().zip(at.top()..at.bottom()) {
            let runs = lines::runs(line, &mut self.colors);
            let node = Node::rich(runs).variant_if("center", is_centered(line));
            self.place(Rect { y, height: 1, ..at }, node.class("line"));
        }
    }

    /// Render the nodes and paint them into `buf`, over what is there.
    pub(in crate::renderer) fn draw(self, buf: &mut Buffer) {
        if self.nodes.is_empty() {
            return;
        }
        let theme = zui::Theme::new("terminal chrome", self.tokens, style::rules());
        let room = zui::Rect::new(
            0.0,
            0.0,
            f32::from(self.area.width),
            f32::from(self.area.height),
        );
        let root = Node::stack().children(self.nodes);
        let frame = zui::render(&root, &theme, room, &MonoMeasure::CELLS);
        cells::paint_in(&frame.list, buf, self.area, &self.colors);
    }
}

fn is_centered(line: &Line<'_>) -> bool {
    line.alignment == Some(ratatui::layout::Alignment::Center)
}
