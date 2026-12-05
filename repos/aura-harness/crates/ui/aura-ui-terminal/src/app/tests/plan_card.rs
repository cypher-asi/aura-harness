//! A plan card in the chat opens its plan in the plan dialog: by a click
//! on any of its rows or the front end's `OpenPlan`, from the call when
//! no file is saved; the dialog closes on Esc, a press off its box and a
//! press on its close button, and reads the plan again once it is saved.

use super::*;
use crate::app::{Dialog, HoverTarget, ToggleTarget};
use crate::components::PLAN_TOOL;
use crate::events::ToolData;
use crate::view::chat::ChatAction;
use ratatui::backend::TestBackend;
use ratatui::Terminal;

pub(super) const ARGS: &str = r###"{"name":"Scale aura to thousands of agents","overview":"Many agents at once.","plan":"## Why\n\nThe hub is one process.","todos":[{"id":"a","content":"Shard the store","status":"in_progress"}]}"###;

/// Show a `create_plan` call of `args` in `app`'s chat, saved when
/// `saved`; returns the id of its message.
pub(super) fn show_plan(app: &mut App, args: &str, saved: bool) -> u64 {
    app.process_command(UiCommand::ShowTool(ToolData {
        id: "plan1".to_string(),
        name: PLAN_TOOL.to_string(),
        args: args.to_string(),
    }));
    if saved {
        save_plan(app);
    }
    (app.messages.iter())
        .find(|m| matches!(m.activity_step(), Some(Activity::Tool(step)) if step.name == PLAN_TOOL))
        .map(|m| m.version().0)
        .expect("the call is in the chat")
}

/// The call of [`show_plan`] finishes: the plan is saved, to a file this
/// computer does not have.
fn save_plan(app: &mut App) {
    app.process_command(UiCommand::CompleteTool {
        id: "plan1".to_string(),
        result: "Plan saved: .aura/plans/gone.plan.md\nCreated plan".to_string(),
        success: true,
    });
}

/// Open a plan longer than any screen in the plan dialog.
pub(super) fn open_long_plan(app: &mut App) {
    let body: String = (0..120)
        .map(|n| format!("Line {n} of the plan.\\n\\n"))
        .collect();
    let args = format!(r#"{{"name":"Long","plan":"{body}"}}"#);
    let id = show_plan(app, &args, true);
    assert!(app.open_plan_card(id));
}

fn screen() -> Terminal<TestBackend> {
    Terminal::new(TestBackend::new(100, 30)).unwrap()
}

/// `app` with a saved plan's card drawn, and its message id.
fn card_drawn() -> (App, Terminal<TestBackend>, u64) {
    let mut app = App::new();
    submit(&mut app, "plan it");
    let id = show_plan(&mut app, ARGS, true);
    let mut terminal = screen();
    draw(&mut app, &mut terminal);
    (app, terminal, id)
}

#[test]
fn a_click_on_any_row_of_a_card_opens_its_plan_from_the_call() {
    for label in ["Created Plan", "Scale aura to thousands"] {
        let (mut app, terminal, _) = card_drawn();
        let at = cell_of(&terminal, label).expect("the card is drawn");
        click_at(&mut app, at);
        assert_eq!(app.dialog(), Some(Dialog::Plan), "{label}");
        assert_eq!(app.state(), AppState::ShowingPlan);
        let shown = drawn_text(&mut app);
        assert!(shown.contains("PLAN"), "{shown}");
        assert!(
            shown.contains("Scale aura to thousands of agents"),
            "{shown}"
        );
        assert!(shown.contains("Many agents at once."), "{shown}");
        assert!(shown.contains("Shard the store"), "{shown}");
        assert!(shown.contains("The hub is one process."), "{shown}");
    }
}

#[test]
fn the_front_ends_open_plan_opens_it_and_a_plain_step_opens_nothing() {
    let (mut app, _, id) = card_drawn();
    assert!(!app.chat_action(ChatAction::OpenPlan { block: id + 1000 }));
    assert_eq!(app.dialog(), None);
    assert!(app.chat_action(ChatAction::OpenPlan { block: id }));
    assert_eq!(app.dialog(), Some(Dialog::Plan));
}

#[test]
fn esc_closes_the_plan() {
    let (mut app, _, id) = card_drawn();
    assert!(app.open_plan_card(id));
    drawn_text(&mut app);
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.dialog(), Some(Dialog::Plan), "the arrows scroll it");
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.dialog(), None);
    assert_eq!(app.state(), AppState::Processing, "back to the turn");
}

#[test]
fn a_press_off_the_box_or_on_its_close_button_closes_the_plan() {
    let (mut app, _, id) = card_drawn();
    assert!(app.open_plan_card(id));
    drawn_text(&mut app);
    let frame = app.modal_area().unwrap().frame;
    click_at(&mut app, (frame.x.saturating_sub(1), frame.y));
    assert_eq!(app.dialog(), None, "off the box");

    assert!(app.open_plan_card(id));
    drawn_text(&mut app);
    let close = app.modal_area().unwrap().close.expect("a close button");
    app.handle_mouse(mouse(MouseEventKind::Moved, close.x, close.y));
    assert!(app.modal_close_lit(), "the pointer lights it");
    click_at(&mut app, (close.x, close.y));
    assert_eq!(app.dialog(), None, "its close button");
    assert!(!app.modal_close_lit());
}

#[test]
fn a_plan_open_while_it_is_written_reads_again_once_saved() {
    let mut app = App::new();
    submit(&mut app, "plan it");
    let id = show_plan(&mut app, r#"{"name":"Half"#, false);
    assert!(app.open_plan_card(id));
    assert_eq!(app.plan_dialog_doc().unwrap().title, "Plan", "no name yet");
    app.process_command(UiCommand::UpdateToolArgs {
        id: "plan1".to_string(),
        args: ARGS.to_string(),
    });
    save_plan(&mut app);
    let doc = app.plan_dialog_doc().unwrap();
    assert_eq!(doc.title, "Scale aura to thousands of agents");
    assert_eq!(doc.todos.len(), 1);
}

#[test]
fn the_pointer_on_any_row_lights_the_whole_card() {
    let (mut app, mut terminal, id) = card_drawn();
    let (x, y) = cell_of(&terminal, "Created Plan").unwrap();
    app.handle_mouse(mouse(MouseEventKind::Moved, x, y));
    assert_eq!(
        app.hover(),
        Some(HoverTarget::Activity(ToggleTarget::Plan(id)))
    );
    draw(&mut app, &mut terminal);
    let theme = crate::Theme::by_name("cyber");
    let buffer = terminal.backend().buffer();
    let (tx, ty) = cell_of(&terminal, "Scale aura to thousands").unwrap();
    assert_eq!(
        buffer[(x, y)].bg,
        theme.colors.surface_hover,
        "the label's row"
    );
    assert_eq!(
        buffer[(tx, ty)].bg,
        theme.colors.surface_hover,
        "the title's row"
    );
}
