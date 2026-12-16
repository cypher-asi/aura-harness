//! Compare checks must not grep prompts from legacy task records.

use super::super::copy::prepare_copy;
use crate::event_loop::tasks::TASKS_DIR;

#[test]
fn task_records_are_out_of_the_copy_while_its_check_runs() {
    let source = tempfile::tempdir().unwrap();
    let runs = tempfile::tempdir().unwrap();
    let records = source.path().join(TASKS_DIR);
    std::fs::create_dir_all(&records).unwrap();
    let prompt = records.join("1.json");
    std::fs::write(&prompt, "rename calc_total").unwrap();

    let (copy, _) = prepare_copy(runs.path(), source.path(), None, None, &[], "a-3").unwrap();
    assert!(!copy.workdir.join(TASKS_DIR).exists());
    assert_eq!(
        std::fs::read_to_string(prompt).unwrap(),
        "rename calc_total"
    );
}
