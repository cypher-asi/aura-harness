//! The model's name in the status line under the input shows a hand and
//! opens the model picker in the window; the rest of the line keeps the
//! arrow.

use super::support::{cell_point, row_of};
use super::*;
use aura_ui::events::ModelOptionView;
use aura_ui_terminal::AppState;
use winit::event::MouseButton;

#[test]
fn the_model_in_the_status_line_shows_a_hand_and_opens_the_picker() {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([UiCommand::SetModels {
        options: vec![ModelOptionView {
            id: "claude/claude-sonnet-4-6".into(),
            label: "Claude Sonnet 4.6".into(),
            local: false,
            installed: true,
            group: "Claude plan".into(),
            provider: Some("claude".into()),
            available: true,
            context_window: None,
        }],
        current: "claude/claude-sonnet-4-6".into(),
        route: None,
        user: None,
        account: None,
        linked: Vec::new(),
        plans: vec!["Claude Max 20x".into()],
        thinking: None,
    }]);
    stage.draw();
    let row = row_of(&stage, "Sonnet 4.6 · auto · CM");
    let text = stage.shell.text();
    let line = text.lines().nth(usize::from(row)).unwrap_or_default();
    let column = |needle: &str| {
        let at = line
            .find(needle)
            .unwrap_or_else(|| panic!("{needle} in {line:?}"));
        u16::try_from(line[..at].chars().count()).unwrap()
    };
    let (model, slug) = (column("Sonnet 4.6") + 2, column("CM"));

    stage.shell.pointer_moved(cell_point(&stage, slug, row));
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Default, "over CM");
    stage.shell.pointer_moved(cell_point(&stage, model, row));
    assert!(stage.shell.tabs.front().tui.hovers_model_button());
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer, "a hand");

    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    assert_eq!(
        stage.shell.tabs.front().tui.state(),
        AppState::SelectingModel
    );
}
