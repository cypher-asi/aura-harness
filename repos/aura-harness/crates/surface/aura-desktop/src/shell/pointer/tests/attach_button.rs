//! The input's attach button with the chat the window draws: Carbon's
//! `add` across its two cells, a click on either opening the file
//! picker, and the files picked waiting under ATTACHED until they are
//! sent with the message.

use super::native_chat::native;
use super::support::cell_point;
use super::*;
use aura_ui::events::UiEvent;
use aura_ui::icon::Icon;
use ratatui::layout::Rect;

const NONE: ModifiersState = ModifiersState::empty();

/// The button's cells, as the UI last drew them.
fn button(stage: &Stage) -> Rect {
    let tui = &stage.shell.tabs.front().tui;
    tui.input_attach_area().expect("the + is drawn")
}

fn click_cell(stage: &mut Stage, col: u16, row: u16) {
    stage.shell.pointer_moved(cell_point(stage, col, row));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
}

/// A file to pick, in a folder of its own the caller removes.
fn notes() -> (std::path::PathBuf, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("aura-attach-button-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("notes.txt");
    std::fs::write(&file, "hello").unwrap();
    (dir, file)
}

#[test]
fn the_plus_is_carbons_add_drawn_across_both_its_cells() {
    let mut stage = native();
    let plus = button(&stage);
    // A small button: its padding, the `+` and the cell it spills into.
    assert_eq!(plus.width, 3);
    let row = stage.shell.shown_row(plus.y).into_owned();
    let cells = &row[usize::from(plus.x)..usize::from(plus.right())];
    assert_eq!(cells[0].symbol(), " ", "the button's padding");
    assert_eq!(cells[1].symbol(), Icon::Add.hosted());
    assert_eq!(cells[2].symbol(), " ", "the cell its icon spills into");

    let scene = stage.shell.frame(stage.now).clone();
    let icon = plus.x + 1;
    let (cell, origin) = (stage.shell.metrics.cell, cell_point(&stage, icon, plus.y));
    let left = origin.x - cell.width / 2.0;
    let (top, bottom) = (origin.y - cell.height / 2.0, origin.y + cell.height / 2.0);
    let right = left + 2.0 * cell.width;
    let inked = (scene.quads.iter())
        .filter(|quad| quad.fill == crate::scene::Fill::Mask)
        .filter(|quad| {
            #[allow(clippy::cast_precision_loss)]
            let (x, y) = (quad.x as f32, quad.y as f32);
            x >= left - 1.0 && x < right && y >= top - 1.0 && y < bottom
        })
        .count();
    assert!(inked > 0, "the icon is painted in the button's cells");
}

#[test]
fn a_click_on_either_half_of_the_plus_opens_the_file_picker() {
    let mut stage = native();
    let tab = stage.shell.tabs.front().id;
    stage.shell.take_effects();
    let plus = button(&stage);
    for col in [plus.x + 1, plus.x + 2] {
        click_cell(&mut stage, col, plus.y);
        stage.draw();
        assert_eq!(
            stage.shell.take_effects(),
            [Effect::PickFiles { tab }],
            "column {col}"
        );
    }
}

#[test]
fn the_plus_lights_under_the_pointer_across_both_cells() {
    let mut stage = native();
    let plus = button(&stage);
    stage
        .shell
        .pointer_moved(cell_point(&stage, plus.x + 1, plus.y));
    stage.draw();
    let hover = stage.shell.tui_theme.colors.surface_hover;
    let row = stage.shell.shown_row(plus.y).into_owned();
    let lit: Vec<bool> = (plus.x..plus.right())
        .map(|x| row[usize::from(x)].bg == hover)
        .collect();
    assert_eq!(lit, [true, true, true]);
}

#[test]
fn a_picked_file_waits_under_attached_and_is_sent_with_the_message() {
    let mut stage = native();
    let tab = stage.shell.tabs.front().id;
    let plus = button(&stage);
    click_cell(&mut stage, plus.x, plus.y);
    stage.draw();
    assert!(stage
        .shell
        .take_effects()
        .contains(&Effect::PickFiles { tab }));

    let (dir, file) = notes();
    stage.shell.files_picked(tab, &[file]);
    stage.draw();
    let tui = &stage.shell.tabs.front().tui;
    let row = &tui.hosted_input().expect("handed over").rows[0];
    let chip = row.chips.first().expect("a chip").clone();
    assert_eq!(&row.text()[chip], "[file 1]");
    let text = stage.shell.text();
    assert!(text.contains("ATTACHED"), "{text}");
    assert!(text.contains("notes.txt"), "the strip names it");

    stage.type_text("read this");
    stage.key(NONE, Press::of(NamedKey::Enter));
    std::fs::remove_dir_all(dir).unwrap();
    let sent = std::iter::from_fn(|| stage.events.try_recv().ok()).find_map(|event| match event {
        UiEvent::UserMessage {
            text, attachments, ..
        } => Some((text, attachments)),
        _ => None,
    });
    let (text, attachments) = sent.expect("the message is sent");
    assert_eq!(text.trim_end(), "[file 1] read this");
    let [file] = attachments.as_slice() else {
        panic!("one attachment: {attachments:?}");
    };
    assert_eq!(
        (
            file.name.as_str(),
            file.data.as_bytes().map(|bytes| &bytes[..])
        ),
        ("notes.txt", Some(&b"hello"[..]))
    );
}

#[test]
fn a_picker_that_fails_asks_for_a_path_instead() {
    let mut stage = native();
    let tab = stage.shell.tabs.front().id;
    stage.type_text("draft");
    stage.shell.picker_failed(tab, "no portal");
    stage.draw();
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(tui.state(), aura_ui_terminal::AppState::AttachPath);
    assert!(stage.shell.text().contains("Attach file:"), "the prompt");
    assert_eq!(tui.input(), "", "draft set aside");
    stage.key(NONE, Press::of(NamedKey::Escape));
    assert_eq!(stage.shell.tabs.front().tui.input(), "draft");
}
