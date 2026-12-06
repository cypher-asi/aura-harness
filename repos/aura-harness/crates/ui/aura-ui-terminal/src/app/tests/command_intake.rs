//! The agents' commands are applied a few milliseconds' worth at a time
//! (see `intake`), so a flood of them holds neither keys nor frames up.

use super::*;
use std::time::Duration;

#[test]
fn commands_left_for_want_of_time_are_applied_next_in_order() {
    let (tx, rx) = mpsc::channel(8);
    let mut app = App::new().with_command_receiver(rx);
    let commands = [
        UiCommand::TurnStarted {
            prompt: Some(aura_ui::events::ShownPrompt::user("go".to_string())),
        },
        UiCommand::StartStreaming,
        UiCommand::AppendText("one ".to_string()),
        UiCommand::AppendText("two ".to_string()),
        UiCommand::AppendText("three".to_string()),
    ];
    for command in commands {
        tx.try_send(command).unwrap();
    }

    // With no time to spare one is applied each time, and the rest wait.
    for waiting in (0..5).rev() {
        app.receive_commands_for(Duration::ZERO);
        assert_eq!(app.commands_waiting(), waiting);
        assert_eq!(app.commands_behind(), waiting > 0);
    }
    let contents: Vec<&str> = app.messages().iter().map(Message::content).collect();
    assert_eq!(contents, ["go", "one two three"]);

    // With time to spare, all that wait are applied at once, in order.
    // (`receive_commands` stops after its few milliseconds of real time,
    // which a busy machine can spend on one; the budget is not tested
    // here.)
    for text in [" four", " five"] {
        tx.try_send(UiCommand::AppendText(text.to_string()))
            .unwrap();
    }
    app.receive_commands_for(Duration::MAX);
    assert_eq!(app.commands_waiting(), 0);
    assert!(!app.commands_behind());
    let contents: Vec<&str> = app.messages().iter().map(Message::content).collect();
    assert_eq!(contents, ["go", "one two three four five"]);
}
