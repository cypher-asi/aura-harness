//! The theme each top-level panel draws with: the user's theme with that
//! panel's own border choice ([`Theme::for_panel`]).
//!
//! The main panel's theme also keeps the line along its body's bottom
//! while sections sit under it (the plan bar, the to-do drawer, the
//! benchmark panel or the queue), so the first of them keeps the rule on
//! its top with the main panel's borders off. Each section's own bottom
//! rule tops the next one.

use crate::{BorderPanel, Theme};
use ratatui::layout::Rect;

/// The themes of the panels on screen this frame.
pub(super) struct PanelThemes {
    /// The left column's
    pub left: Theme,
    /// The chat column's, and everything drawn in it
    pub main: Theme,
    /// The right column's upper panel's
    pub kernel: Theme,
    /// The right column's lower panel's
    pub side: Theme,
}

impl PanelThemes {
    /// Each panel's theme from `theme`, the main panel's with its bottom
    /// rule when any of `sections`, the rows under the chat body, has
    /// height.
    pub(super) fn new(theme: &Theme, sections: &[Rect]) -> Self {
        let under_main = sections.iter().any(|rows| rows.height > 0);
        Self {
            left: theme.for_panel(BorderPanel::Left),
            main: theme
                .for_panel(BorderPanel::Main)
                .with_body_bottom_rule(under_main),
            kernel: theme.for_panel(BorderPanel::Kernel),
            side: theme.for_panel(BorderPanel::Side),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PanelBorders;

    #[test]
    fn each_panel_gets_its_own_choice_and_main_its_rule_over_sections() {
        let borders = PanelBorders::all(false).with(BorderPanel::Kernel, true);
        let theme = Theme::cyber().with_borders(borders);
        let shown = [Rect::new(0, 10, 40, 0), Rect::new(0, 10, 40, 3)];
        let themes = PanelThemes::new(&theme, &shown);
        assert!(!themes.left.panel_borders);
        assert!(!themes.main.panel_borders);
        assert!(themes.kernel.panel_borders);
        assert!(!themes.side.panel_borders);
        assert!(themes.main.body_bottom_rule);
        assert!(!themes.side.body_bottom_rule);

        let none = [Rect::new(0, 10, 40, 0)];
        assert!(!PanelThemes::new(&theme, &none).main.body_bottom_rule);
    }
}
