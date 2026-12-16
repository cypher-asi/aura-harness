use super::*;

#[test]
fn only_an_observed_completed_finish_records_its_time() {
    for state in [
        TaskState::Completed,
        TaskState::Failed,
        TaskState::Open,
        TaskState::Closed,
        TaskState::Cancelled,
    ] {
        let mut view = TaskView {
            state,
            updated_ms: 10,
            ..TaskView::default()
        };
        record_finish(&mut view, 42);
        assert_eq!(view.updated_ms, 42);
        assert_eq!(
            view.completed_ms,
            (state == TaskState::Completed).then_some(42)
        );
    }
}
