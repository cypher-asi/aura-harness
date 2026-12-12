//! A copy button the terminal drew in a block's rows, a boot console's
//! on its header, in the chat the window draws: a click copies the log
//! and never folds the console, the button shows the check until the
//! flash is over, and a click on the rest of the header still folds it.

use super::native_chat::{click, spot};
use super::*;
use crate::chat::hits::{hit_in, ChatHit, Spot, SpotKind};
use aura_ui::events::{BootHistory, BootStageState, BootUpdate, MessageData, MessageRole};
use aura_ui_terminal::design::COPIED_FLASH;

/// A stage whose chat the window draws, holding one finished boot
/// console.
fn console() -> Stage {
    let mut stage = stage();
    stage.seed(false);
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
    stage
        .shell
        .commands([UiCommand::LoadConversation(vec![console])]);
    stage.draw();
    stage.draw();
    stage
}

/// The console's block: its id and revision.
fn console_block(stage: &Stage) -> (u64, u64) {
    let view = stage
        .shell
        .tabs
        .front()
        .tui
        .chat_view()
        .expect("handed over");
    let block = view.doc.blocks.last().expect("the console");
    (block.id, block.revision)
}

/// Solid quads about a row tall over `at` in a frame drawn now.
fn covers_at(stage: &mut Stage, at: Point) -> usize {
    stage.shell.dirty = true;
    let row = stage.shell.metrics.cell.height;
    let scene = stage.shell.frame(stage.now).clone();
    #[allow(clippy::cast_possible_truncation)]
    let (x, y) = (at.x as i32, at.y as i32);
    #[allow(clippy::cast_precision_loss)]
    let row_tall = |quad: &crate::scene::Quad| quad.h as f32 <= row + 1.0;
    (scene.quads.iter())
        .filter(|quad| quad.fill == crate::scene::Fill::Solid && row_tall(quad))
        .filter(|quad| (quad.x..quad.right()).contains(&x))
        .filter(|quad| (quad.y..quad.y + i32::try_from(quad.h).unwrap()).contains(&y))
        .count()
}

#[test]
fn the_header_copy_button_copies_the_log_and_never_folds_the_console() {
    let mut stage = console();
    let before = console_block(&stage);
    let copy = spot(&stage, |hit| matches!(hit, ChatHit::RowCopy { .. }));
    stage.shell.pointer_moved(copy);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer);
    click(&mut stage, copy);
    stage.draw();

    let transcript = (stage.shell.tabs.front().tui.messages().iter())
        .find_map(|message| message.boot_console().map(|c| c.transcript()))
        .expect("the console");
    assert_eq!(stage.shell.take_effects(), [Effect::Copy(transcript)]);
    assert_eq!(console_block(&stage), before, "the console did not fold");
    assert!(!stage.shell.painter.chat().folding(stage.now));
    let view = stage
        .shell
        .tabs
        .front()
        .tui
        .chat_view()
        .expect("handed over");
    let copied = view
        .copied_row
        .as_ref()
        .expect("the button shows it copied");
    assert_eq!((copied.block, copied.index), (before.0, 0));
    assert_eq!(
        stage.shell.painter.chat().hit(copy),
        Some(ChatHit::RowCopy {
            block: before.0,
            index: 0
        }),
        "still lit under the pointer"
    );

    let shown = covers_at(&mut stage, copy);
    stage.shell.tabs.front_mut().tui.age_copied(COPIED_FLASH);
    stage.shell.tabs.front_mut().tui.tick();
    stage.draw();
    let view = stage
        .shell
        .tabs
        .front()
        .tui
        .chat_view()
        .expect("handed over");
    assert!(view.copied_row.is_none(), "reverted");
    let rest = covers_at(&mut stage, copy);
    assert_eq!(shown, rest + 1, "the check is painted over the button");
}

#[test]
fn the_rest_of_the_header_still_folds_the_console() {
    let mut stage = console();
    let (id, revision) = console_block(&stage);
    let toggle = spot(
        &stage,
        |hit| matches!(hit, ChatHit::RowToggle { block, row: 0 } if *block == id),
    );
    click(&mut stage, toggle);
    stage.draw();
    assert!(stage.shell.take_effects().is_empty(), "nothing copied");
    assert_ne!(console_block(&stage).1, revision, "the console opened");
}

#[test]
fn a_button_on_a_row_that_folds_takes_the_click_before_the_row() {
    let spots = [
        Spot {
            rect: [0.0, 0.0, 100.0, 10.0],
            kind: SpotKind::RowToggle { row: 0 },
        },
        Spot {
            rect: [80.0, 0.0, 100.0, 10.0],
            kind: SpotKind::RowCopy { index: 0 },
        },
    ];
    let at = |x| hit_in(7, &spots, 20.0, Point::new(x, 25.0));
    assert_eq!(at(90.0), Some(ChatHit::RowCopy { block: 7, index: 0 }));
    assert_eq!(at(40.0), Some(ChatHit::RowToggle { block: 7, row: 0 }));
    assert_eq!(
        at(90.0).and_then(ChatHit::action),
        Some(aura_ui_terminal::view::chat::ChatAction::CopyRow { block: 7, index: 0 })
    );
}
