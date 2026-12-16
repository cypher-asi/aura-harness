//! A node-and-edge canvas: a workflow's graph, edited by pointer and keys,
//! drawn by the terminal in box characters and by the desktop window in
//! its own shapes. Nothing here knows how either draws it.
//!
//! - [`graph`]: the nodes, the edges and the rules an edit keeps
//! - [`view`]: pan, zoom and the detail a zoom draws at
//! - [`index`]: what is where, bucketed so large graphs stay cheap
//! - [`pick`]: what the pointer means, with reach that stays the same
//!   on screen at every zoom
//! - [`route`]: an edge's right-angled route
//! - [`snap`]: snapping a dragged node to the others, and its guides
//! - [`editor`]: selection, hover, drag, connect, pan and zoom
//! - [`actions`]: what a right click offers: add, duplicate, disconnect
//!   and remove
//! - [`run`]: a workflow's runs and their steps
//! - [`term`]: the canvas in a terminal
//! - [`viewport`]: where any canvas of cells is looked at (pan, zoom, the
//!   cells it was drawn in and whether a front end draws it); the GRAPH
//!   and SWARM tabs' canvases hold one

pub mod actions;
pub mod core;
pub mod editor;
pub mod graph;
pub mod index;
pub mod pick;
pub mod route;
pub mod run;
pub mod snap;
pub mod term;
pub mod view;
pub mod viewport;

pub use editor::{Editor, Gesture, Selected};
pub use graph::{AgentStep, Edge, Edit, EditError, Graph, Node, NodeKind, Placement, Trigger};
pub use index::{Hit, Index};
pub use pick::{DROP_NODE_REACH, DROP_PORT_REACH, EDGE_REACH, PORT_REACH};
pub use route::{Frame, Route};
pub use run::{duration, Run, RunStatus, RunStep};
pub use snap::{Guide, Snap, SNAP_REACH};
pub use view::{CanvasRect, Detail, View, LEVELS, MAX_ZOOM, MIN_ZOOM, NODE_H, NODE_W};

#[cfg(test)]
mod actions_tests;
#[cfg(test)]
mod drag_tests;
#[cfg(test)]
mod snap_tests;
#[cfg(test)]
mod tests;
