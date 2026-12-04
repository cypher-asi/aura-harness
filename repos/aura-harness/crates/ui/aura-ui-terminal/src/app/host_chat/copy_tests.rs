//! A copy button drawn in a block's rows (a boot console's header) in
//! the chat the front end draws: handed over with the block, it copies
//! what the grid's button copies, never folds its row, and shows the
//! check until `COPIED_FLASH` passes.

use super::*;
use crate::components::CODE_COPY;
use crate::design::COPIED_FLASH;
use crate::events::{BootHistory, BootStageState, BootUpdate, MessageData, MessageRole, UiCommand};
use crate::view::chat::BlockRole;
use aura_ui::icon::Icon;
use std::sync::Arc;

/// Draw `app` wide enough for a console's copy button.
fn draw(app: &mut App) {
    let theme = Theme::by_name("cyber");
    let backend = ratatui::backend::TestBackend::new(200, 40);
    let mut terminal = ratatui::Terminal::new(backend).expect("a test terminal");
    let drawn = terminal.draw(|frame| crate::renderer::render(frame, app, &theme));
    drawn.expect("drawn");
}

/// A hosted chat holding one finished boot console.
fn console_chat() -> App {
    let mut app = App::new();
    let updates = vec![
        BootUpdate::Begin {
            title: "Moving to the cloud".into(),
        },
        BootUpdate::Stage {
            key: "create".into(),
            label: "Creating machine".into(),
            state: BootStageState::Done { ms: 900 },
        },
        BootUpdate::End {
            ok: true,
            summary: "Now running in the cloud.".into(),
        },
    ];
    let console = MessageData {
        timestamp_ms: Some(1_700_000_000_000),
        boot: Some(BootHistory {
            id: "b1".into(),
            updates,
            at_ms: Vec::new(),
            elapsed_ms: Some(4_200),
        }),
        ..MessageData::new(MessageRole::System, "")
    };
    app.process_command(UiCommand::LoadConversation(vec![console]));
    app.set_host_chat(true);
    app.set_host_icons(true);
    draw(&mut app);
    app
}

/// The console's block as handed over.
fn console_block(app: &App) -> Arc<crate::view::chat::ChatBlock> {
    let view = app.chat_view().expect("handed over");
    Arc::clone(view.doc.blocks.last().expect("the console"))
}

#[test]
fn a_consoles_header_hands_its_copy_button_over_at_its_cells() {
    let app = console_chat();
    let block = console_block(&app);
    assert_eq!(block.role, BlockRole::Rows);
    assert_eq!(block.copies.len(), 1, "{:?}", block.copies);
    let copy = block.copies[0];
    assert_eq!(copy.row, 0, "on the header");
    assert_eq!(usize::from(copy.width), CODE_COPY.width());
    let Some(Element::Mono(rows)) = block.elements.first() else {
        panic!("the console's rows");
    };
    assert_eq!(
        usize::from(copy.column + copy.width),
        rows[0].width(),
        "at the header's right end"
    );
}

#[test]
fn a_click_on_the_row_copy_button_copies_the_log_and_never_folds() {
    let mut app = console_chat();
    let block = console_block(&app);
    let expanded = app.messages()[0].is_expanded();
    assert!(app.chat_action(ChatAction::CopyRow {
        block: block.id,
        index: 0
    }));
    let transcript = app.messages()[0]
        .boot_console()
        .expect("console")
        .transcript();
    assert_eq!(app.select.copy_pending_text.as_deref(), Some(&*transcript));
    assert_eq!(app.select.copy_label.as_deref(), Some("the boot log"));
    assert_eq!(app.messages()[0].is_expanded(), expanded, "not folded");

    draw(&mut app);
    let copied = (app.chat_view().and_then(|view| view.copied_row.clone())).expect("the check");
    assert_eq!((copied.block, copied.index), (block.id, 0));
    let text: String = copied.button.spans.iter().map(|s| &*s.content).collect();
    assert!(text.contains(Icon::Checkmark.hosted()), "{text}");
    assert!(text.contains("Copied"), "{text}");
    assert_eq!(copied.button.width(), CODE_COPY.width(), "same cells");

    app.age_copied(COPIED_FLASH);
    app.tick();
    draw(&mut app);
    assert!(
        app.chat_view()
            .is_some_and(|view| view.copied_row.is_none()),
        "reverted"
    );
}

#[test]
fn a_copy_button_the_block_does_not_have_copies_nothing() {
    let mut app = console_chat();
    let block = console_block(&app);
    assert!(!app.chat_action(ChatAction::CopyRow {
        block: block.id,
        index: 1
    }));
    assert!(!app.chat_action(ChatAction::CopyRow {
        block: block.id + 1_000,
        index: 0
    }));
    assert!(app.select.copy_pending_text.is_none());
}
