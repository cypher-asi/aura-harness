//! What the canvas's own tools keep between frames, apart from the
//! editor: the permanent agents a node can be, for "Add agent"
//! (`menu.rs`), and the run bar (`run_bar.rs`).

use super::run_bar::RunBar;

/// The canvas tools' state of an open workflow.
#[derive(Debug, Clone, Default)]
pub struct CanvasTools {
    /// The permanent agents a node can be, as the core named them with
    /// the workflow; empty until it has
    pub(crate) definitions: Vec<String>,
    pub(crate) run_bar: RunBar,
}
