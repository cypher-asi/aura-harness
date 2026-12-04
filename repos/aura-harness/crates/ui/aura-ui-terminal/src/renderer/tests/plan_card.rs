//! A `create_plan` call shows as a plan card, a block of its own:
//! "Creating plan..." over its title while it runs, "Created Plan" in the
//! same block once the plan is saved; the doc handed to a front end that
//! draws the chat holds the card in both states.

use crate::events::{ToolData, UiCommand};
use crate::view::chat::Element;
use crate::App;
use ratatui::backend::TestBackend;
use ratatui::Terminal;

const ARGS: &str = r#"{"name":"Scale aura to thousands of agents","plan":"Why."}"#;

fn show(app: &mut App, id: &str, name: &str, args: &str) {
    app.process_command(UiCommand::ShowTool(ToolData {
        id: id.into(),
        name: name.into(),
        args: args.into(),
    }));
}

fn complete(app: &mut App, id: &str, success: bool) {
    app.process_command(UiCommand::CompleteTool {
        id: id.into(),
        result: "Plan saved: .aura/plans/gone.plan.md".into(),
        success,
    });
}

fn screen(app: &mut App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| crate::render(frame, app, &crate::Theme::cyber()))
        .unwrap();
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The plan cards of the doc handed over, as `label title`.
fn doc_cards(app: &mut App) -> Vec<String> {
    app.set_host_chat(true);
    screen(app);
    let doc = &app.chat_view().expect("handed over").doc;
    let cards = (doc.blocks.iter())
        .flat_map(|block| block.elements.iter())
        .filter_map(|element| match element {
            Element::PlanCard(card) => Some(format!("{} {}", card.label(), card.title)),
            _ => None,
        })
        .collect();
    app.set_host_chat(false);
    cards
}

#[test]
fn a_running_plan_call_is_a_creating_card_and_no_step() {
    let mut app = App::new();
    show(&mut app, "p1", "create_plan", r#"{"name":"Scale au"#);
    let early = screen(&mut app);
    assert!(early.contains("Creating plan..."), "{early}");
    assert!(!early.contains("create_plan"), "no step header: {early}");
    app.process_command(UiCommand::UpdateToolArgs {
        id: "p1".into(),
        args: ARGS.into(),
    });
    let shown = screen(&mut app);
    assert!(shown.contains("Scale aura to thousands"), "{shown}");
    assert!(shown.contains('╭') && shown.contains('╯'), "a rounded box");
}

#[test]
fn a_saved_plan_turns_the_same_card_to_created() {
    let mut app = App::new();
    show(&mut app, "p1", "create_plan", ARGS);
    assert_eq!(
        doc_cards(&mut app),
        ["Creating plan... Scale aura to thousands of agents"]
    );
    complete(&mut app, "p1", true);
    let shown = screen(&mut app);
    assert!(shown.contains("Created Plan"), "{shown}");
    assert!(!shown.contains("Creating plan..."), "{shown}");
    assert_eq!(
        doc_cards(&mut app),
        ["Created Plan Scale aura to thousands of agents"]
    );
}

#[test]
fn a_plan_card_is_a_block_of_its_own_among_steps_and_a_failed_call_a_step() {
    let mut app = App::new();
    show(&mut app, "r1", "read_file", r#"{"path":"a.rs"}"#);
    complete(&mut app, "r1", true);
    show(&mut app, "p1", "create_plan", ARGS);
    complete(&mut app, "p1", true);
    show(&mut app, "r2", "read_file", r#"{"path":"b.rs"}"#);
    complete(&mut app, "r2", true);
    app.set_host_chat(true);
    screen(&mut app);
    let doc = &app.chat_view().unwrap().doc;
    let cards = (doc.blocks.iter())
        .filter(|block| matches!(block.elements.as_slice(), [Element::PlanCard(_)]))
        .count();
    assert_eq!(cards, 1, "the card alone in its block");
    assert_eq!(doc.blocks.len(), 3, "the steps either side stay apart");

    let mut failed = App::new();
    show(&mut failed, "p1", "create_plan", ARGS);
    complete(&mut failed, "p1", false);
    assert!(doc_cards(&mut failed).is_empty(), "a failed call is a step");
}
