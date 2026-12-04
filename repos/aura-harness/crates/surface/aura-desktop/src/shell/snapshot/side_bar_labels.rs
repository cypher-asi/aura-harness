//! The side panel's bar shows every label in full at the sizes the
//! window is commonly opened at: FILES, REPO, TRACE and TASKS, then
//! PROCESSES' pulse and HOST's computer as icon tabs; with a channel open,
//! MEMBERS, INFO, QUEUE, TASKS and HISTORY.

use super::gaps::WINDOWS;
use super::panel_rest::open_channel;
use crate::geom::Size;
use crate::shell::tests::{stage, Stage};
use aura_ui_terminal::{Pane, PaneTab, SidePanelTab};

/// The side bar's labels and icon tabs, drawn as the window shows them.
fn side_bar(h: &mut Stage) -> (Vec<String>, Vec<PaneTab>) {
    h.shell.frame(h.now);
    h.shell.chrome.bar_tabs(Pane::Side)
}

/// A seeded window `width` by `height` pixels at `scale`.
fn window((width, height, scale): (f32, f32, f32)) -> Stage {
    let mut h = stage();
    super::fixtures::seed(&mut h);
    h.shell.resized(Size::new(width, height), scale);
    h
}

#[test]
fn the_side_bar_shows_its_labels_in_full_at_common_window_sizes() {
    for size in WINDOWS {
        let mut h = window(size);
        let (labels, icons) = side_bar(&mut h);
        assert_eq!(labels, ["FILES", "REPO", "TRACE", "TASKS"], "{size:?}");
        let icons_wanted = [SidePanelTab::Processes, SidePanelTab::Host].map(PaneTab::Side);
        assert_eq!(icons, icons_wanted, "{size:?}");
    }
}

#[test]
fn a_channels_side_bar_shows_its_labels_in_full_at_common_window_sizes() {
    for size in WINDOWS {
        let mut h = window(size);
        open_channel(&mut h);
        let (labels, icons) = side_bar(&mut h);
        let wanted = ["MEMBERS", "INFO", "QUEUE", "TASKS", "HISTORY"];
        assert_eq!(labels, wanted, "{size:?}");
        assert!(icons.is_empty(), "{size:?}: {icons:?}");
    }
}
