use super::*;

fn output(attempt: u32, text: &str) -> RunOutput {
    RunOutput {
        attempt,
        text: text.to_string(),
        ..RunOutput::default()
    }
}

fn shown(run: &RunOutputView) -> Vec<String> {
    run.shown().map(Cow::into_owned).collect()
}

fn run_of<'a>(logs: &'a MergeRunnerLogs, id: &str) -> &'a RunOutputView {
    logs.run(id).unwrap_or_else(|| panic!("no run {id}"))
}

#[test]
fn output_splits_into_lines_across_parts_and_keeps_the_newest() {
    let mut logs = MergeRunnerLogs::default();
    logs.apply("q3", output(1, "── q3\ntest a ... o"));
    logs.apply("q3", output(1, "k\ntest b"));
    let run = run_of(&logs, "q3");
    assert_eq!(shown(run), ["── q3", "test a ... ok", "test b"]);
    assert_eq!(run.line(2).as_deref(), Some("test b"));
    assert_eq!(run.line(3), None);
    assert!(!run.has_earlier());

    let many: String = (0..RUN_LINES + 3).map(|n| format!("line {n}\n")).collect();
    logs.apply("q3", output(1, &many));
    let run = run_of(&logs, "q3");
    assert_eq!(run.len(), RUN_LINES);
    assert!(run.has_earlier());
    // "── q3" and "test a ... ok", then `test b` joined with `line 0`
    // and the next two: three more than fit.
    assert_eq!(run.dropped, 2 + 3);
    assert_eq!(
        run.shown().last().as_deref(),
        Some(&*format!("line {}", RUN_LINES + 2))
    );
    assert_eq!(run.line(0).as_deref(), Some("line 3"));
}

#[test]
fn a_part_of_many_lines_is_taken_in_without_losing_its_order() {
    let mut logs = MergeRunnerLogs::default();
    let lines = 2 * RUN_LINES + 17;
    let many: String = (0..lines).map(|n| format!("line {n}\n")).collect();
    logs.apply("q3", output(1, &many));
    let run = run_of(&logs, "q3");
    assert_eq!(run.len(), RUN_LINES);
    assert_eq!(run.dropped, lines - RUN_LINES);
    assert_eq!(
        run.line(0).as_deref(),
        Some(&*format!("line {}", lines - RUN_LINES))
    );
    assert_eq!(run.partial, "");
}

#[test]
fn lines_are_cleaned_on_the_way_in() {
    let mut logs = MergeRunnerLogs::default();
    let text = "\x1b[32mok\x1b[0m\r\n\tindented\nCompiling 1/3\rCompiling 3/3\nhalf \x1b[1mway";
    logs.apply("q3", output(1, text));
    let run = run_of(&logs, "q3");
    assert_eq!(
        shown(run),
        ["ok", "    indented", "Compiling 3/3", "half way"]
    );
    assert_eq!(run.lines.back().map(String::as_str), Some("Compiling 3/3"));
}

#[test]
fn a_new_attempt_starts_over_and_a_cut_log_says_so() {
    let mut logs = MergeRunnerLogs::default();
    logs.apply("q3", output(1, "first try\n"));
    let first = run_of(&logs, "q3").generation;
    let cut = RunOutput {
        skipped: 4096,
        path: Some("/work/logs/q3-2.log".to_string()),
        ..output(2, "second try\n")
    };
    logs.apply("q3", cut);
    let run = run_of(&logs, "q3");
    assert_eq!(shown(run), ["second try"]);
    assert!(run.cut);
    assert_eq!(run.path.as_deref(), Some("/work/logs/q3-2.log"));
    assert_ne!(run.generation, first);
}

#[test]
fn a_restart_replaces_what_was_held_instead_of_adding_it_again() {
    let mut logs = MergeRunnerLogs::default();
    logs.apply("q3", output(1, "a\nb\n"));
    let first = run_of(&logs, "q3").generation;
    // The panel opened again: the new watch reads the log from its start.
    let again = RunOutput {
        restart: true,
        ..output(1, "a\nb\nc\n")
    };
    logs.apply("q3", again);
    let run = run_of(&logs, "q3");
    assert_eq!(shown(run), ["a", "b", "c"]);
    assert_ne!(run.generation, first);
    logs.apply("q3", output(1, "d\n"));
    let run = run_of(&logs, "q3");
    assert_eq!(run.len(), 4);
    assert_ne!(run.generation, first);
}
