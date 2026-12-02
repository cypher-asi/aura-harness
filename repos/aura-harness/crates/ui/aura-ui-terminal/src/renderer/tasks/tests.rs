use super::*;
use crate::components::{CellState, StatusDot};
use crate::events::{AgentSummary, TodoState, TodoView, UiCommand};
use crate::view::ListItem;
use ratatui::text::Line;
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
        path: ".aura/plans/b.plan.md".into(),
        name: "b".into(),
        todos: vec![TodoView {
            content: "step".into(),
            state: TodoState::Pending,
            assignee: None,
            task: Some("tb".into()),
            proof: None,
        }],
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
            items: vec![TodoView {
                content: "lex".into(),
                state: TodoState::Pending,
                assignee: None,
                task: None,
                proof: None,
            }],
            ..TaskView::default()
        },
        TaskView {
            id: "request".into(),
            title: "Build it".into(),
            agent_name: "Lead".into(),
            items: vec![TodoView {
                content: "Write the parser".into(),
                state: TodoState::InProgress,
                assignee: Some("coder".into()),
                task: Some("part".into()),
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
        !screen.contains("lex"),
        "a task's own list is not listed: {screen}"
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
fn a_long_title_wraps_in_the_first_tier_clear_of_the_time_then_its_detail_in_the_second() {
    let long = "Write the parser for the escape sequences and the string literals it meets";
    let mut tasks = coder_tasks();
    tasks[1].items[0].content = long.into();
    tasks[0].updated_ms = detail::now_ms();
    let mut app = App::new();
    app.process_command(UiCommand::SetTasks(tasks));
    let buffer = buffer_of(&mut app, 14);
    let screen = text_of(&buffer);
    let lines: Vec<&str> = screen.lines().collect();
    let item = lines.iter().position(|l| l.contains("◐")).expect(&screen);
    let detail = wrapped_whole(&lines, item, long);

    let task = lines.iter().position(|l| l.contains("now")).expect(&screen);
    assert!(
        lines[task].contains("Write the"),
        "the time beside the title's first row:\n{screen}"
    );
    assert!(
        lines[task + 1].contains("literals"),
        "the rest under it:\n{screen}"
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
        content: content.into(),
        state,
        assignee: None,
        task: task.map(Into::into),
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
    app
}

#[test]
fn an_earlier_round_lists_its_items_and_a_replaced_failure_is_muted() {
    let mut app = two_rounds();
    let buffer = buffer_of(&mut app, 12);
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
fn work_of_today_goes_under_today_in_first_tier_capitals_at_the_icon_column() {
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
    assert_eq!(buffer[(4, 0)].fg, Theme::default().colors.list_primary);
}

/// The name row of `task` as the list draws it.
fn task_line(task: &TaskView, app: &App, theme: &Theme) -> Line<'static> {
    let icon = task_icon(task, false, app, theme);
    let mut item = ListItem::new(CellState::Normal, icon, "t");
    item.titles = vec!["t".to_string()];
    item.lines(40, theme).into_iter().next().unwrap()
}

/// The name row of `todo` as the list draws it.
fn todo_line(todo: &TodoView, theme: &Theme) -> Line<'static> {
    let icon = mark::TaskMark::of_todo(todo).icon(theme);
    let mut item = ListItem::new(CellState::Normal, icon, &todo.content);
    item.titles = vec![todo.content.clone()];
    item.lines(40, theme).into_iter().next().unwrap()
}

/// The first mark a row draws, and its color.
fn first_mark(line: &Line<'_>) -> (String, Option<ratatui::style::Color>) {
    line.spans
        .iter()
        .find(|span| !span.content.trim().is_empty())
        .map(|span| (span.content.trim().to_string(), span.style.fg))
        .unwrap_or_default()
}

/// Work not started yet is an empty box, in muted, and reads as pending.
#[test]
fn a_task_not_started_shows_an_empty_box() {
    let app = App::new();
    let theme = Theme::default();
    let task = TaskView {
        state: TaskState::Open,
        ..TaskView::default()
    };
    assert_eq!(
        first_mark(&task_line(&task, &app, &theme)),
        ("☐".to_string(), Some(theme.colors.muted))
    );
    assert_eq!(
        mark::TaskMark::of_task(TaskState::Open, false).word(),
        "pending"
    );
    let todo = TodoView {
        content: "Wire the middleware".to_string(),
        state: TodoState::Pending,
        assignee: None,
        task: None,
        proof: None,
    };
    assert_eq!(
        first_mark(&todo_line(&todo, &theme)),
        ("☐".to_string(), Some(theme.colors.muted))
    );
    assert_eq!(mark::TaskMark::of_todo(&todo).word(), "pending");
}

/// Done work gets the filled success dot. Closed work gets a green check
/// and reads as done. Dropped work gets a muted barred circle.
#[test]
fn a_closed_task_shows_a_green_check_and_reads_as_done() {
    let app = App::new();
    let theme = Theme::default();
    let row = |state| {
        let task = TaskView {
            state,
            ..TaskView::default()
        };
        first_mark(&task_line(&task, &app, &theme))
    };
    let done = StatusDot::Ok;
    assert_eq!(
        row(TaskState::Completed),
        (done.glyph().to_string(), Some(done.color(&theme)))
    );
    assert_eq!(done.color(&theme), theme.colors.success, "it reads as done");
    assert_eq!(
        row(TaskState::Closed),
        ("✓".to_string(), Some(theme.colors.success))
    );
    assert_eq!(
        mark::TaskMark::of_task(TaskState::Closed, false).word(),
        "done"
    );
    assert_eq!(
        row(TaskState::Cancelled),
        (mark::CANCELLED_MARK.to_string(), Some(theme.colors.muted))
    );
}

/// A proved to-do keeps the success dot. One closed, or completed without
/// proof, shows a green check and says done. A dropped one stays cancelled.
#[test]
fn a_closed_todo_says_done_with_a_green_check() {
    let theme = Theme::default();
    let todo = |state, proved: bool| TodoView {
        content: "Write the lexer".to_string(),
        state,
        assignee: None,
        task: None,
        proof: proved.then_some(crate::events::TodoProof::Marked),
    };
    let done = StatusDot::Ok;
    let cases = [
        (
            todo(TodoState::Completed, true),
            done.glyph(),
            done.color(&theme),
            "done",
        ),
        (
            todo(TodoState::Completed, false),
            "✓",
            theme.colors.success,
            "done",
        ),
        (
            todo(TodoState::Closed, false),
            "✓",
            theme.colors.success,
            "done",
        ),
        (
            todo(TodoState::Cancelled, false),
            mark::CANCELLED_MARK,
            theme.colors.muted,
            "cancelled",
        ),
    ];
    for (todo, glyph, color, word) in cases {
        let shown = first_mark(&todo_line(&todo, &theme));
        assert_eq!(shown, (glyph.to_string(), Some(color)), "{:?}", todo.state);
        assert_eq!(
            mark::TaskMark::of_todo(&todo).word(),
            word,
            "{:?}",
            todo.state
        );
    }
}
