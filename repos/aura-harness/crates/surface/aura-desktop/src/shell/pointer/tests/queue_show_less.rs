//! The queued-messages panel on the desktop: `+N more` expands it, `Show
//! less` under its entries collapses it back, and `+N more` expands it
//! again.

use super::support::{cell_of, click_on, more_label};
use super::*;

/// A chat with eight messages queued, `m1` to `m8`.
fn eight_queued() -> Stage {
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
    stage.shell.commands([UiCommand::SetQueue(queue)]);
    stage.draw();
    stage
}

#[test]
fn show_less_collapses_what_more_expanded_in_the_queue_panel() {
    let mut stage = eight_queued();
    let more = more_label(&stage).expect("+N more in the header");
    // At the list pitch the first view's rows hold four entries.
    assert!(cell_of(&stage, "m4 ").is_some());
    assert!(cell_of(&stage, "m5 ").is_none());
    assert!(cell_of(&stage, "Show less").is_none());

    click_on(&mut stage, &more);
    assert!(cell_of(&stage, "m5 ").is_some(), "expands");
    assert!(cell_of(&stage, "Show less").is_some());

    click_on(&mut stage, "Show less");
    assert!(cell_of(&stage, "m5 ").is_none(), "collapses");
    assert!(cell_of(&stage, "Show less").is_none());
    assert_eq!(more_label(&stage), Some(more.clone()));

    click_on(&mut stage, &more);
    assert!(cell_of(&stage, "m5 ").is_some(), "again");
    assert!(cell_of(&stage, "Show less").is_some());
}
