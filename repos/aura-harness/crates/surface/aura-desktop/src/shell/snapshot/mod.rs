//! Whole screens of the window, drawn offscreen by the CPU rasterizer,
//! so the terminal UI, the painter and the input path are exercised
//! together without a display or a GPU; and the scenes the benchmarks
//! in [`super::bench`] time.
//!
//! Set `AURA_DESKTOP_SNAPSHOTS=<dir>` to also write each screen as a PNG
//! with its text beside it.
//!
//! Set `AURA_DESKTOP_GPU=1` on a machine with a graphics adapter to draw
//! each screen with [`crate::gpu`] as well, and check it against the CPU
//! rasterizer's picture of the same quads.

mod agents_tabs;
mod channel_active;
mod edit_dialog;
mod first_heading;
mod fixtures;
mod flows;
mod gaps;
mod graph;
mod graph_more;
mod graph_pinned;
mod integration_page;
mod list_rows;
mod member_card;
mod merge_card;
mod native_chat;
mod panel_docs;
mod panel_items;
mod panel_lists;
mod panel_projects;
mod panel_rest;
mod panels;
mod plan_badge;
mod plan_usage;
mod profile_plans;
mod programmed;
mod screens;
mod side_bar_labels;
mod support;
mod swarm;
mod swarm_graph;
mod tabs;
mod text_menu;
mod workflow_panel;

pub use fixtures::{agent, seed, steps};
pub use flows::flow;
pub use panels::{on_row, on_trace};
pub use support::report;
mod task_groups;
