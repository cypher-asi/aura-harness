//! The default view's pick: the item in progress, the history row, the
//! items waiting on the user, then the rest, and every active entry left
//! out counted.

use super::super::fit::{fit, left_out, Measure};
use super::super::Entry;
use crate::events::{MergeEntryView, MergeStateView, TodoState, TodoView};

fn item(content: &str, state: TodoState) -> TodoView {
    TodoView {
        id: None,
        content: content.to_owned(),
        state,
        assignee: Some("RUS403".to_owned()),
        task: None,
        blocked_by: None,
        ready: false,
        proof: None,
    }
}

fn waiting(content: &str) -> TodoView {
    item(
        &TodoView::needs_you_content(content, "approve it"),
        TodoState::Pending,
    )
}

fn merge(id: &str, state: MergeStateView) -> MergeEntryView {
    MergeEntryView {
        id: id.to_owned(),
        branch: format!("aura/{id}"),
        state,
        ..MergeEntryView::default()
    }
}

const fn history() -> Entry<'static> {
    Entry::History {
        open: false,
        gap: true,
    }
}

/// Each entry two rows (the history row one, after its blank row).
const MEASURE: Measure = Measure::rows(60);

/// The active entries among `shown`.
fn active_in(entries: &[Entry<'_>], shown: &[usize]) -> usize {
    shown.iter().filter(|&&at| entries[at].is_open()).count()
}

/// The screenshot's list: two items waiting on the user before the one
/// in progress, its merge landing after it, a pending item, another
/// waiting on the user, then the history row.
macro_rules! screenshot_entries {
    ($entries:ident) => {
        let (first, second, third) = (waiting("Pay"), waiting("Sign"), waiting("Rotate"));
        let current = item("Fix the drawer", TodoState::InProgress);
        let pending = item("Write the docs", TodoState::Pending);
        let landing = merge("q1069", MergeStateView::Running);
        let $entries = [
            Entry::Open(&first),
            Entry::Open(&second),
            Entry::Open(&current),
            Entry::Merge(&landing),
            Entry::Open(&pending),
            Entry::Open(&third),
            history(),
        ];
    };
}

#[test]
fn items_waiting_on_the_user_take_the_room_before_a_merge_or_pending_item() {
    screenshot_entries!(entries);
    // The item in progress, the history row, then the three waiting.
    assert_eq!(
        fit(&entries, 10, None, MEASURE),
        (vec![0, 1, 2, 5, 6], true)
    );
    assert_eq!(left_out(&entries, &[0, 1, 2, 5, 6]), [3, 4]);
    // Less room: the first waiting in list order.
    assert_eq!(fit(&entries, 6, None, MEASURE), (vec![0, 2, 6], true));
    assert_eq!(left_out(&entries, &[0, 2, 6]), [1, 3, 4, 5]);
    // Room for all but one: the pending item, last after the anchor.
    assert_eq!(
        fit(&entries, 12, None, MEASURE),
        (vec![0, 1, 2, 3, 5, 6], true)
    );
}

#[test]
fn shown_and_left_out_always_add_up_to_the_active_entries() {
    screenshot_entries!(entries);
    let active = entries.iter().filter(|e| e.is_open()).count();
    assert_eq!(active, 6, "five items and the merge landing");
    for room in 0..=16 {
        let (shown, more) = fit(&entries, room, None, MEASURE);
        let hidden = left_out(&entries, &shown).len();
        assert_eq!(active_in(&entries, &shown) + hidden, active, "room {room}");
        assert_eq!(more, hidden > 0, "room {room}");
        assert!(shown.contains(&2), "the item in progress, room {room}");
        assert!(shown.windows(2).all(|w| w[0] < w[1]), "list order");
        // A row moving on its own never shows while one waiting doesn't.
        let all_waiting = [0, 1, 5].iter().all(|at| shown.contains(at));
        let other = [3, 4].iter().any(|at| shown.contains(at));
        assert!(all_waiting || !other, "room {room}: {shown:?}");
    }
}

#[test]
fn without_an_item_in_progress_the_first_waiting_on_the_user_shows() {
    let pending = item("Write the docs", TodoState::Pending);
    let asks = waiting("Pay");
    let entries = [
        Entry::Open(&pending),
        Entry::Open(&pending),
        Entry::Open(&asks),
    ];
    assert_eq!(fit(&entries, 2, None, MEASURE), (vec![2], true));
    assert_eq!(
        fit(&entries, 1, None, MEASURE),
        (vec![2], true),
        "cut short"
    );
}

#[test]
fn an_open_merge_left_out_counts_and_an_ended_one_does_not() {
    let current = item("Fix the drawer", TodoState::InProgress);
    let (queued, running) = (
        merge("q1", MergeStateView::Queued),
        merge("q2", MergeStateView::Running),
    );
    let (landed, failed) = (
        merge("q3", MergeStateView::Merged),
        merge("q4", MergeStateView::Failed),
    );
    let done = TodoView {
        proof: None,
        ..item("Old", TodoState::Completed)
    };
    let entries = [
        Entry::Open(&current),
        Entry::Merge(&queued),
        Entry::Merge(&running),
        Entry::History {
            open: true,
            gap: true,
        },
        Entry::Closed(&done),
        Entry::Merge(&landed),
        Entry::Merge(&failed),
    ];
    assert_eq!(left_out(&entries, &[0]), [1, 2]);
    // Scrolled to the history, the open entries above are still counted.
    let (shown, _) = fit(&entries, 6, Some(3), MEASURE);
    assert_eq!(shown, [3, 4, 5]);
    assert_eq!(left_out(&entries, &shown), [0, 1, 2]);
}
