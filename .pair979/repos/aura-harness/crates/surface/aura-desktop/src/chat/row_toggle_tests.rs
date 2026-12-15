//! A click on any row of a block of steps that does something does it,
//! as the terminal's click there does: the group's header, each of its
//! steps, the `records for this turn` fold under an open thought, and
//! each record it lists, which opens in the Kernel view.

use super::hits::ChatHit;
use super::tests::{hosted, paint};
use super::ChatPainter;
use aura_ui::events::{RecordStatus, RecordSummary, ToolData, UiCommand};
use aura_ui_terminal::view::chat::{BlockRole, ChatAction, ChatBlock, Element};
use aura_ui_terminal::{App, Message, MessageRole};

/// When the clock reads now, in Unix milliseconds.
fn now_ms() -> u64 {
    u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap()
}

/// A kernel record `seq` of a user prompt, stamped at `ts_ms`.
fn record(seq: u64, ts_ms: u64) -> RecordSummary {
    RecordSummary {
        seq,
        timestamp: "12:00:00".to_string(),
        full_hash: String::new(),
        hash_suffix: String::new(),
        tx_kind: "UserPrompt".to_string(),
        sender: String::new(),
        message: String::new(),
        action_count: 0,
        effect_status: String::new(),
        status: RecordStatus::Ok,
        info: String::new(),
        what: String::new(),
        group: String::new(),
        detail: String::new(),
        error_details: String::new(),
        tx_id: String::new(),
        agent_id: String::new(),
        ts_ms,
        policy: None,
    }
}

/// An app whose chat holds a finished turn of a thought and a read, as
/// one group of steps, closed, with records 2 and 3 written during it.
fn turn() -> App {
    let mut app = App::new();
    app.add_message(Message::new(MessageRole::User, "fix it"));
    let now = now_ms();
    app.process_command(UiCommand::NewRecord(record(2, now)));
    app.process_command(UiCommand::NewRecord(record(3, now + 5)));
    app.process_command(UiCommand::StartThinking);
    app.process_command(UiCommand::FinishThinking);
    app.process_command(UiCommand::ShowTool(ToolData {
        id: "t1".to_string(),
        name: "read_file".to_string(),
        args: r#"{"path":"src/main.rs"}"#.to_string(),
    }));
    app.process_command(UiCommand::CompleteTool {
        id: "t1".to_string(),
        result: "fn main() {}".to_string(),
        success: true,
    });
    app.process_command(UiCommand::Complete);
    hosted(&mut app);
    app
}

/// The chat's block of steps.
fn steps(app: &App) -> &ChatBlock {
    let doc = &app.chat_view().expect("handed over").doc;
    (doc.blocks.iter())
        .find(|block| block.role == BlockRole::Rows)
        .expect("a block of steps")
}

/// The rows of the block of steps, as text.
fn rows(app: &App) -> Vec<String> {
    let lines = steps(app)
        .elements
        .iter()
        .find_map(|element| match element {
            Element::Mono(lines) => Some(lines),
            _ => None,
        })
        .expect("its rows");
    let text = |line: &ratatui::text::Line<'_>| -> String {
        line.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect()
    };
    lines.iter().map(text).collect()
}

/// The first row of the block of steps holding `needle`.
fn row_of(app: &App, needle: &str) -> usize {
    let rows = rows(app);
    (rows.iter().position(|row| row.contains(needle)))
        .unwrap_or_else(|| panic!("no row holds {needle:?}: {rows:#?}"))
}

/// Click the row of the block of steps holding `needle` where the
/// window painted it, as the window does: what is under the pointer is
/// that row, and its action goes to the App. Returns whether the App
/// did anything.
fn click(app: &mut App, needle: &str) -> bool {
    let mut painter = ChatPainter::default();
    paint(app, &mut painter);
    let (block, row) = (steps(app).id, row_of(app, needle));
    let at = painter
        .find(|hit| *hit == ChatHit::RowToggle { block, row })
        .unwrap_or_else(|| panic!("row {row} ({needle:?}) takes no click"));
    let action = painter.hit(at).and_then(ChatHit::action);
    assert_eq!(action, Some(ChatAction::ToggleRow { block, row }));
    let done = app.chat_action(ChatAction::ToggleRow { block, row });
    hosted(app);
    done
}

/// The turn's group opened, then its thought.
fn open_thought() -> App {
    let mut app = turn();
    assert!(click(&mut app, "2 steps"), "the group opens");
    assert!(click(&mut app, "Thought"), "the thought opens");
    app
}

#[test]
fn a_click_on_a_step_inside_a_group_opens_and_closes_that_step() {
    let mut app = turn();
    assert!(click(&mut app, "2 steps"));
    let open_group = rows(&app);
    assert!(
        open_group.iter().any(|row| row.contains("Read main.rs")),
        "{open_group:#?}"
    );

    assert!(click(&mut app, "Read main.rs"), "the read opens");
    let open_step = rows(&app);
    assert!(open_step.len() > open_group.len(), "{open_step:#?}");
    assert!(
        open_step.iter().any(|row| row.contains("fn main() {}")),
        "its result shows: {open_step:#?}"
    );

    assert!(click(&mut app, "Read main.rs"), "and closes");
    assert_eq!(rows(&app), open_group);
}

#[test]
fn the_records_row_inside_a_group_folds_open_and_closed() {
    let mut app = open_thought();
    let closed = rows(&app);
    assert!(
        closed
            .iter()
            .any(|row| row.contains("records for this turn")),
        "{closed:#?}"
    );
    assert!(!closed.iter().any(|row| row.contains("#2  UserPrompt")));

    assert!(click(&mut app, "records for this turn"));
    let open = rows(&app);
    let records = row_of(&app, "records for this turn");
    assert_eq!(row_of(&app, "#2  UserPrompt"), records + 1, "{open:#?}");
    assert_eq!(row_of(&app, "#3  UserPrompt"), records + 2, "{open:#?}");
    assert!(app.detail_view().is_none(), "it folds in place");

    assert!(click(&mut app, "records for this turn"));
    assert_eq!(rows(&app), closed);
}

#[test]
fn a_record_listed_inside_a_group_opens_in_the_kernel_view() {
    let mut app = open_thought();
    assert!(click(&mut app, "records for this turn"));

    assert!(click(&mut app, "#3  UserPrompt"));
    assert!(app.detail_view().is_some(), "the Kernel view opened");
    let shown = app.selected_record_data().map(|record| record.seq);
    assert_eq!(shown, Some(3));
}

#[test]
fn a_row_that_does_nothing_takes_no_click() {
    let mut app = open_thought();
    let block = steps(&app);
    let (id, toggles) = (block.id, block.toggles.clone());
    let rows = rows(&app);
    let idle = (0..rows.len())
        .find(|row| !toggles.contains(row))
        .expect("a row of the thought's text");
    let mut painter = ChatPainter::default();
    paint(&app, &mut painter);
    let found = painter.find(|hit| {
        *hit == ChatHit::RowToggle {
            block: id,
            row: idle,
        }
    });
    assert_eq!(found, None, "row {idle} ({:?})", rows[idle]);
    let asked = ChatAction::ToggleRow {
        block: id,
        row: idle,
    };
    assert!(!app.chat_action(asked), "the App ignores it too");
}
