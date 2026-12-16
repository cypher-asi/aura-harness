//! The plan bar's count with the share of the step under way: drawn
//! after the count while the step has finished sub-work, and the count
//! alone, as before, while it has none.

use super::*;
use crate::events::StepShare;

/// The bar's row of the plan, with the plan's step under way at `step`.
fn drawn(step: Option<StepShare>) -> String {
    let mut app = App::new();
    let view = PlanView {
        step,
        ..plan_view(Some("Building"))
    };
    app.process_command(UiCommand::SetPlan(Some(view)));
    let rows = rows(&mut app);
    let [at] = plan_rows(&rows)[..] else {
        panic!("one plan row:\n{}", rows.join("\n"));
    };
    rows[at].clone()
}

#[test]
fn the_bar_draws_the_share_of_the_step_under_way_after_the_count() {
    let half = StepShare {
        step: 2,
        percent: 50,
    };
    let row = drawn(Some(half));
    assert!(row.contains("1/3 · 50%"), "{row}");
}

#[test]
fn a_step_without_finished_sub_work_draws_the_count_alone() {
    let row = drawn(None);
    assert!(row.contains("1/3"), "{row}");
    assert!(!row.contains('%'), "{row}");
}
