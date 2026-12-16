//! The tabs of an open workflow's right-hand panel: HISTORY, its runs and
//! each run's detail, shown whenever a workflow opens, and NODE, the
//! settings of the node selected on the canvas.
//!
//! They are a type of their own rather than more [`super::super::SidePanelTab`]s,
//! so the side tab an agent or a channel shows is kept while a workflow is
//! on screen.

use crate::app::tab_bar::TabLayout;

/// A tab of an open workflow's right-hand panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkflowTab {
    /// Every run, newest first; a run opens its detail here
    #[default]
    History,
    /// The node selected on the canvas
    Node,
}

impl WorkflowTab {
    /// Every tab, in the order the bar draws them.
    pub const ALL: [Self; 2] = [Self::History, Self::Node];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::History => "HISTORY",
            Self::Node => "NODE",
        }
    }

    /// Label for bars too narrow for `label`.
    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::History => "HIS",
            Self::Node => "NOD",
        }
    }

    /// The tabs' cells in a header bar `width` columns wide, as drawn and
    /// as clicks are mapped back.
    #[must_use]
    pub fn layout(width: u16) -> TabLayout<Self> {
        TabLayout::new(Self::ALL, Self::label, Self::short_label, width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tab_bar::TabFit;

    #[test]
    fn the_bar_lists_history_then_node_and_history_is_the_default() {
        assert_eq!(WorkflowTab::default(), WorkflowTab::History);
        let bar = WorkflowTab::layout(40);
        let tabs: Vec<_> = bar.cells.iter().map(|cell| cell.tab).collect();
        assert_eq!(tabs, WorkflowTab::ALL);
        assert_ne!(bar.fit, TabFit::Short, "full labels at 40 columns");
        assert_eq!(WorkflowTab::History.label(), "HISTORY");
        assert_eq!(WorkflowTab::Node.label(), "NODE");
    }

    #[test]
    fn a_narrow_bar_shortens_the_labels_and_clicks_map_back() {
        let bar = WorkflowTab::layout(9);
        assert_eq!(bar.fit, TabFit::Short);
        assert_eq!(WorkflowTab::History.short_label(), "HIS");
        let wide = WorkflowTab::layout(40);
        let node = wide.cells.last().map(|cell| cell.start).unwrap_or_default();
        assert_eq!(wide.tab_at(node + 1), Some(WorkflowTab::Node));
        assert_eq!(wide.tab_at(1), Some(WorkflowTab::History));
    }
}
