//! The queued-messages panel on the desktop: `+N more` expands it, `Show
//! less` under its entries collapses it back, and `+N more` expands it
//! again, with the conversation on the grid or painted natively.

use super::support::{cell_of, click_on, more_label};
use super::*;

/// A chat with eight messages queued, `m1` to `m8`, with the
/// conversation painted natively when `native`.
fn eight_queued(native: bool) -> Stage {
    use aura_ui::events::QueuedItemView;

    let queue = (1..=8)
        .map(|id| QueuedItemView {
            id,
            text: format!("m{id}"),
            editable: true,
            urgent: false,
        })
        .collect();
    let mut stage = stage();
    stage.seed(false);
    stage.shell.tabs.front_mut().tui.set_host_chat(native);
    stage.shell.commands([UiCommand::SetQueue(queue)]);
    stage.draw();
    stage
}

#[test]
fn show_less_collapses_what_more_expanded_in_the_queue_panel() {
    for native in [false, true] {
        let mut stage = eight_queued(native);
        let more = more_label(&stage).expect("+N more in the header");
        assert!(cell_of(&stage, "m5 ").is_some(), "native {native}");
        assert!(cell_of(&stage, "m6 ").is_none(), "native {native}");
        assert!(cell_of(&stage, "Show less").is_none(), "native {native}");

        click_on(&mut stage, &more);
        assert!(cell_of(&stage, "m6 ").is_some(), "native {native}: expands");
        assert!(cell_of(&stage, "Show less").is_some(), "native {native}");

        click_on(&mut stage, "Show less");
        assert!(
            cell_of(&stage, "m6 ").is_none(),
            "native {native}: collapses"
        );
        assert!(cell_of(&stage, "Show less").is_none(), "native {native}");
        assert_eq!(more_label(&stage), Some(more.clone()), "native {native}");

        click_on(&mut stage, &more);
        assert!(cell_of(&stage, "m6 ").is_some(), "native {native}: again");
        assert!(cell_of(&stage, "Show less").is_some(), "native {native}");
    }
}
