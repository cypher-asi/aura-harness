//! Input methods fed through the shell as winit hands them over, in the
//! orders Windows, X11 and Wayland send them (decision 24 of
//! `docs/desktop-native-chat.md`), with the input box drawn natively.

use super::{heard, ImeRequests, ImeState};
use crate::geom::{Point, Size};
use crate::shell::keys::Press;
use crate::shell::tests::{stage, Stage};
use aura_ui::events::{MessageData, MessageRole, UiCommand, UiEvent};
use winit::event::Ime;
use winit::keyboard::{ModifiersState, NamedKey};

mod cancel;
mod caret;
mod compose;
mod states;
mod wrap;

/// A chat with an agent, its input box drawn natively.
fn native() -> Stage {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.tabs.front_mut().tui.set_host_chat(true);
    let said = |role, text: &str| UiCommand::ShowMessage(MessageData::new(role, text));
    stage.shell.commands([
        said(MessageRole::User, "say hello in Japanese"),
        said(
            MessageRole::Assistant,
            "\u{3053}\u{3093}\u{306b}\u{3061}\u{306f}",
        ),
    ]);
    draw(&mut stage);
    draw(&mut stage);
    assert!(stage.shell.wants_ime(), "the input is drawn natively");
    stage
}

fn draw(stage: &mut Stage) {
    stage.shell.frame(stage.now);
}

/// The input method's event `ime`, as the window hears it.
fn ime(stage: &mut Stage, ime: Ime) {
    heard(&mut stage.shell, ime, stage.now);
}

/// The input method composing `text`, its caret `cursor` bytes in.
fn preedit(stage: &mut Stage, text: &str, cursor: Option<usize>) {
    let cursor = cursor.map(|at| (at, at));
    ime(stage, Ime::Preedit(text.to_string(), cursor));
}

/// The end of composing as Windows and X11 send it: the preedit
/// cleared, then the text committed.
fn commit(stage: &mut Stage, text: &str) {
    ime(stage, Ime::Preedit(String::new(), None));
    ime(stage, Ime::Commit(text.to_string()));
}

/// `press` from the window, with `held` down.
#[allow(clippy::needless_pass_by_value)]
fn press_with(stage: &mut Stage, held: ModifiersState, press: Press) {
    stage.shell.modifiers_changed(held);
    stage.shell.key_from_window(&press, stage.now);
    stage.shell.modifiers_changed(ModifiersState::empty());
}

fn press(stage: &mut Stage, named: NamedKey) {
    press_with(stage, ModifiersState::empty(), Press::of(named));
}

/// Keys typing `text` from the window, one per character.
fn typed(stage: &mut Stage, text: &str) {
    let mut buffer = [0; 4];
    for c in text.chars() {
        let key = Press::typing(c.encode_utf8(&mut buffer));
        press_with(stage, ModifiersState::empty(), key);
    }
}

/// What the App holds typed.
fn input(stage: &Stage) -> String {
    stage.shell.tabs.front().tui.input().to_string()
}

/// The text row `index` of the input was painted with, after a frame.
fn painted(stage: &mut Stage, index: usize) -> String {
    draw(stage);
    let input = stage.shell.painter.chat().input();
    input
        .row_text(index)
        .expect("the row is painted")
        .to_string()
}

/// The messages sent to the session since the last call.
fn sent(stage: &mut Stage) -> Vec<String> {
    std::iter::from_fn(|| stage.events.try_recv().ok())
        .filter_map(|event| match event {
            UiEvent::UserMessage { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

/// Where the input method's window goes, after a frame.
fn area(stage: &mut Stage) -> (Point, Size) {
    draw(stage);
    stage.shell.ime_area().expect("a caret painted")
}

/// Row `index` of the input as painted: left, top, right and bottom.
fn row(stage: &Stage, index: usize) -> [f32; 4] {
    let input = stage.shell.painter.chat().input();
    input.row(index).expect("the row is painted")
}

/// Whether `at` is inside `frame`, its right edge included.
fn inside([x0, y0, x1, y1]: [f32; 4], at: Point) -> bool {
    at.x >= x0 && at.x <= x1 && at.y >= y0 && at.y < y1
}
