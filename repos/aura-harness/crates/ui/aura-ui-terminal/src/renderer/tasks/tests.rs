use super::*;
use crate::events::{AgentSummary, TodoState, TodoView, UiCommand};
use ratatui::{backend::TestBackend, Terminal};

/// The buffer after drawing the TASKS tab into a 60-column frame
/// `height` rows tall.
fn buffer_of(app: &mut App, height: u16) -> ratatui::buffer::Buffer {
    let mut terminal = Terminal::new(TestBackend::new(60, height)).unwrap();
    terminal
        .draw(|frame| {
            let area = frame.area();
            render_tasks(frame, area, area, app, &Theme::default());
        })
        .unwrap();
    terminal.backend().buffer().clone()
}

fn text_of(buffer: &ratatui::buffer::Buffer) -> String {
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The screen after drawing the TASKS tab into a 60x4 frame.
fn drawn(app: &mut App) -> String {
    text_of(&buffer_of(app, 8))
}

#[test]
fn plans_of_other_agents_only_say_so_when_no_task_is_hidden() {
    let mut app = App::new();
    let agent = |id: &str| AgentSummary {
        id: id.into(),
        name: id.to_uppercase(),
        project_id: Some("site".into()),
        ..AgentSummary::default()
    };
    app.process_command(UiCommand::SetAgents(vec![agent("a"), agent("b")]));
    app.process_command(UiCommand::SetActiveAgent("a".into()));
    app.process_command(UiCommand::SetPlans(vec![PlanView {
        step: None,
        path: ".aura/plans/b.plan.md".into(),
        name: "b".into(),
        todos: vec![round_todo("step", TodoState::Pending, Some("tb"))],
        changed_ms: None,
        stage: None,
    }]));
    assert!(app.task_list().rows().is_empty());
    assert_eq!(app.task_list().hidden(), 0);
    assert_eq!(app.task_list().hidden_plans(), 1);

    let screen = drawn(&mut app);
    assert!(screen.contains("No plans for this agent"), "{screen}");
    assert!(!screen.contains("No tasks yet."), "{screen}");
}

/// A Lead's request whose item a Coder's task does.
fn coder_tasks() -> Vec<TaskView> {
    vec![
        TaskView {
            id: "part".into(),
            title: "Parse".into(),
            state: TaskState::Completed,
            agent_name: "Coder".into(),
            assignee: Some("coder".into()),
            parent: Some("request".into()),
            items: vec![round_todo("lex", TodoState::Pending, None)],
            ..TaskView::default()
        },
        TaskView {
            id: "request".into(),
            title: "Build it".into(),
            agent_name: "Lead".into(),
            items: vec![TodoView {
                id: None,
                content: "Write the parser".into(),
                state: TodoState::InProgress,
                assignee: Some("coder".into()),
                task: Some("part".into()),
                ready: false,
                proof: None,
            }],
            ..TaskView::default()
        },
    ]
}

#[test]
fn row_icons_sit_under_the_headers_arrow_and_tasks_one_level_in() {
    let mut app = App::new();
    app.process_command(UiCommand::SetTasks(coder_tasks()));
    app.task_list.open_every_plan();
    let screen = drawn(&mut app);
    let lines: Vec<&str> = screen.lines().collect();
    let column = |line: &str, glyph: char| {
        line.chars()
            .position(|c| c == glyph)
            .unwrap_or_else(|| panic!("no {glyph} in:\n{screen}"))
    };
    assert_eq!(
        lines[0].trim_end_matches(['┃', '│', ' ']),
        " ▾  EARLIER",
        "{screen}"
    );
    assert!(lines[1].contains("No Plan"), "{screen}");
    assert!(lines[2].contains("Write the parser"), "{screen}");
    assert!(
        lines[3].contains("coder · working"),
        "its detail row: {screen}"
    );
    assert!(
        lines[4].contains("Write the parser"),
        "a task is titled by the item it does: {screen}"
    );
    assert!(
        lines.get(5).is_none_or(|l| l.contains("coder ·")),
        "{screen}"
    );
    assert!(!screen.contains("Parse "), "{screen}");
    assert_eq!(column(lines[2], '◐'), column(lines[1], '▾'), "{screen}");
    // The task sits one level in, its detail under its name.
    assert!(column(lines[4], '●') > column(lines[2], '◐'), "{screen}");
    assert!(
        !screen.contains("Build it"),
        "the request has no row: {screen}"
    );
    assert!(!screen.contains("Lead"), "{screen}");
    assert!(
        lines[6].contains("Plan: lex"),
        "the task previews its own checklist: {screen}"
    );
}

/// The column `needle` starts at on row `y` of `lines`.
fn column_of(lines: &[&str], y: usize, needle: &str) -> usize {
    lines[y][..lines[y].find(needle).unwrap()].chars().count()
}

/// Check that `title` is shown whole from row `item` of `lines` on, every
/// word in order and none cut, over more than one row, and return the row
/// of the detail under it.
fn wrapped_whole(lines: &[&str], item: usize, title: &str) -> usize {
    let screen = lines.join("\n");
    let words: Vec<&str> = title.split(' ').collect();
    let detail = item
        + 1
        + lines[item + 1..]
            .iter()
            .position(|l| l.contains("coder ·"))
            .expect(&screen);
    assert!(
        detail > item + 1,
        "the title takes more than a row:\n{screen}"
    );
    let shown: Vec<&str> = lines[item..detail]
        .iter()
        .flat_map(|row| row.split_whitespace())
        .filter(|word| words.contains(word))
        .collect();
    assert_eq!(shown, words, "every word, in order, none cut:\n{screen}");
    assert!(!screen.contains('…'), "{screen}");
    detail
}

#[test]
fn the_plan_preview_prefers_the_link_then_the_checklist_then_the_initial_approach() {
    let plans = [PlanView {
        path: "parser.plan.md".into(),
        name: "Parser".into(),
        ..PlanView::default()
    }];
    let mut task = TaskView {
        plan: Some("parser.plan.md".into()),
        items: vec![round_todo("Lex the input", TodoState::Pending, None)],
        initial_plan: Some("\n  Inspect the grammar\nWrite parser".into()),
        ..TaskView::default()
    };
    assert_eq!(detail::plan_text(&task, &plans), "Plan: Parser");
    assert_eq!(detail::plan_text(&task, &[]), "Plan: parser.plan.md");
    task.plan = None;
    assert_eq!(detail::plan_text(&task, &plans), "Plan: Lex the input");
    task.items.clear();
    assert_eq!(
        detail::plan_text(&task, &plans),
        "Plan: Inspect the grammar"
    );
    task.initial_plan = Some(" \n".into());
    assert_eq!(detail::plan_text(&task, &plans), "No plan recorded");
}

#[test]
fn a_long_title_wraps_in_the_first_tier_then_its_status_and_plan_align_under_it() {
    let long = "Write the parser for the escape sequences and the string literals it meets";
    let mut tasks = coder_tasks();
    tasks[1].items[0].content = long.into();
    tasks[0].updated_ms = 900_000;
    let mut app = App::new();
    app.process_command(UiCommand::SetTasks(tasks));
    app.task_list.open_every_plan();
    let buffer = buffer_of(&mut app, 14);
    let screen = text_of(&buffer);
    let lines: Vec<&str> = screen.lines().collect();
    let item = lines.iter().position(|l| l.contains("◐")).expect(&screen);
    let detail = wrapped_whole(&lines, item, long);

    let task = lines.iter().position(|l| l.contains('●')).expect(&screen);
    let status = wrapped_whole(&lines, task, long);
    assert!(
        lines[status]
            .trim_end_matches(['┃', '│', ' '])
            .ends_with("coder · done"),
        "unknown completion time: {screen}"
    );
    let task_title = column_of(&lines, task, "Write");
    assert_eq!(column_of(&lines, status, "coder"), task_title, "{screen}");
    assert_eq!(
        column_of(&lines, status + 1, "Plan:"),
        task_title,
        "{screen}"
    );
    let title = column_of(&lines, item, "Write");
    assert_eq!(column_of(&lines, item + 1, "literals"), title, "{screen}");
    assert_eq!(column_of(&lines, detail, "coder"), title, "{screen}");

    let colors = Theme::default().colors;
    let cell = |y: usize, needle: &str| {
        let x = column_of(&lines, y, needle);
        buffer[(u16::try_from(x).unwrap(), u16::try_from(y).unwrap())].fg
    };
    assert_eq!(cell(item, "Write"), colors.list_primary);
    assert_eq!(cell(item + 1, "literals"), colors.list_primary);
    assert_eq!(cell(detail, "coder"), colors.list_secondary);
}

const ROUND_PLAN: &str = ".aura/plans/ch.plan.md";

fn round_todo(content: &str, state: TodoState, task: Option<&str>) -> TodoView {
    TodoView {
        id: None,
        content: content.into(),
        state,
        assignee: None,
        task: task.map(Into::into),
        ready: false,
        proof: None,
    }
}

fn failed_try(id: &str) -> TaskView {
    TaskView {
        id: id.into(),
        title: format!("Work ONLY in the worktree {id}"),
        state: TaskState::Failed,
        agent_id: format!("agent-{id}"),
        assignee: Some("coder".into()),
        parent: Some("b1".into()),
        plan: Some(ROUND_PLAN.into()),
        plan_todo: Some("a".into()),
        ..TaskView::default()
    }
}

fn round_build(id: &str, items: Vec<TodoView>) -> TaskView {
    TaskView {
        id: id.into(),
        title: format!("asked {id}"),
        agent_id: "lead".into(),
        plan: Some(ROUND_PLAN.into()),
        builds: true,
        items,
        ..TaskView::default()
    }
}

/// Two rounds of the plan: `b1` with two failed tries, then `b2`.
fn two_rounds() -> App {
    let mut app = App::new();
    app.process_command(UiCommand::SetPlans(vec![PlanView {
        step: None,
        path: ROUND_PLAN.into(),
        name: "ch".into(),
        todos: vec![round_todo("new", TodoState::Pending, None)],
        changed_ms: None,
        stage: None,
    }]));
    app.process_command(UiCommand::SetTasks(vec![
        round_build("b2", vec![round_todo("new", TodoState::Pending, None)]),
        failed_try("t2"),
        failed_try("t1"),
        round_build(
            "b1",
            vec![round_todo(
                "Add the store",
                TodoState::InProgress,
                Some("t2"),
            )],
        ),
    ]));
    app.task_list.open_every_plan();
    app
}

#[test]
fn an_earlier_round_lists_its_items_and_a_replaced_failure_is_muted() {
    let mut app = two_rounds();
    let buffer = buffer_of(&mut app, 16);
    let screen = text_of(&buffer);
    let lines: Vec<&str> = screen.lines().collect();
    let at = |needle: &str| {
        lines
            .iter()
            .position(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("no {needle:?}:\n{screen}"))
    };
    let round = at("asked b1");
    assert!(lines[round].contains("0/1"), "{screen}");
    assert!(lines[round + 1].contains("Add the store"), "{screen}");
    let tries: Vec<usize> = (round + 3..lines.len())
        .filter(|&y| lines[y].contains("Add the store"))
        .collect();
    assert_eq!(tries.len(), 2, "{screen}");
    assert!(
        lines[tries[0] + 1].contains("failed, done by a newer task"),
        "{screen}"
    );
    assert!(lines[tries[1] + 1].contains("failed"), "{screen}");
    assert!(!screen.contains("Work ONLY"), "{screen}");

    let theme = Theme::default();
    let icon_color = |y: usize| {
        let y = u16::try_from(y).unwrap();
        (0..buffer.area.width)
            .map(|x| &buffer[(x, y)])
            .find(|cell| ["●", "○"].contains(&cell.symbol()))
            .map_or_else(|| panic!("no dot on row {y}:\n{screen}"), |cell| cell.fg)
    };
    assert_eq!(
        icon_color(tries[0]),
        theme.colors.muted,
        "t1 was replaced by t2"
    );
    assert_eq!(
        icon_color(tries[1]),
        theme.colors.error,
        "t2 is the newest try"
    );
}

#[test]
fn work_of_today_goes_under_today_in_heading_capitals_at_the_icon_column() {
    let mut app = App::new();
    let now = aura_core_types::time::now_ms();
    let tasks = coder_tasks()
        .into_iter()
        .map(|task| TaskView {
            updated_ms: now,
            ..task
        })
        .collect();
    app.process_command(UiCommand::SetTasks(tasks));
    app.task_list.open_every_plan();
    let buffer = buffer_of(&mut app, 4);
    let screen = text_of(&buffer);
    let lines: Vec<&str> = screen.lines().collect();
    assert_eq!(
        lines[0].trim_end_matches(['┃', '│', ' ']),
        " ▾  TODAY",
        "{screen}"
    );
    let arrow = lines[1].chars().position(|c| c == '▾');
    assert_eq!(
        arrow,
        Some(1),
        "the header starts where the icons do: {screen}"
    );
    assert_eq!(
        buffer[(1, 0)].fg,
        Theme::default().colors.muted,
        "its chevron"
    );
    assert_eq!(buffer[(4, 0)].fg, Theme::default().colors.list_secondary);
}
