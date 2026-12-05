//! The power menu: picking from it, force quit's question, a stop moving
//! through its steps, and the exit each ending leaves for the host.

use super::*;
use crate::events::{BuildCheck, PowerProgress, PowerStop, StopStage, UiCommand, UiEvent};
use crossterm::event::{KeyEvent, KeyModifiers};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use tokio::sync::mpsc;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::empty())
}

fn new_app() -> (App, mpsc::Receiver<UiEvent>) {
    let (tx, rx) = mpsc::channel(8);
    (App::new().with_event_sender(tx), rx)
}

fn draw(app: &mut App) -> Terminal<TestBackend> {
    let mut terminal = Terminal::new(TestBackend::new(100, 32)).unwrap();
    let theme = crate::Theme::by_name("cyber");
    terminal
        .draw(|frame| crate::renderer::render(frame, app, &theme))
        .unwrap();
    terminal
}

fn screen_text(terminal: &Terminal<TestBackend>) -> String {
    let buffer = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            out.push_str(buffer[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

fn progress(stop: PowerStop, stage: StopStage) -> UiCommand {
    UiCommand::PowerProgress(PowerProgress { stop, stage })
}

fn stopped(stop: PowerStop, check: BuildCheck) -> UiCommand {
    progress(
        stop,
        StopStage::Stopped {
            unfinished: 0,
            check,
        },
    )
}

fn broken() -> BuildCheck {
    BuildCheck::Failed {
        command: "cargo build --bin aura".into(),
        errors: vec!["src/main.rs:3:5: error[E0425]: cannot find value `x`".into()],
    }
}

#[test]
fn the_menu_offers_the_three_choices_at_the_top_right() {
    let (mut app, _rx) = new_app();
    app.open_power_menu();
    assert_eq!(app.modal(), Some(crate::app::ModalKind::Power));
    let terminal = draw(&mut app);
    let text = screen_text(&terminal);
    for label in ["Shut down", "Restart", "Force quit…"] {
        assert!(text.contains(label), "{label} in\n{text}");
    }
    let area = app.power.area.expect("the menu was drawn");
    assert_eq!(area.right(), 100, "against the right edge");
}

#[test]
fn enter_on_restart_asks_the_session_to_stop() {
    let (mut app, mut rx) = new_app();
    app.open_power_menu();
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter));
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::PowerStop(PowerStop::Restart))
    ));
    assert!(matches!(
        app.power_stage(),
        Some(PowerStage::Stopping {
            stop: PowerStop::Restart,
            ..
        })
    ));
    assert_eq!(app.power_exit(), None, "not before the stop ends");
}

#[test]
fn a_click_on_shut_down_starts_the_stop_and_a_click_off_closes_the_menu() {
    let (mut app, mut rx) = new_app();
    app.open_power_menu();
    draw(&mut app);
    let area = app.power.area.unwrap();
    let click = |column, row| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::empty(),
    };
    app.handle_mouse(click(0, 20));
    assert!(app.power_stage().is_none(), "a press off it closes it");

    app.open_power_menu();
    draw(&mut app);
    app.handle_mouse(click(area.x + 2, area.y + 1));
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::PowerStop(PowerStop::Shutdown))
    ));
}

#[test]
fn esc_closes_the_menu_and_leaves_the_app_running() {
    let (mut app, _rx) = new_app();
    app.open_power_menu();
    app.handle_key(key(KeyCode::Esc));
    assert!(app.power_stage().is_none());
    assert_eq!(app.power_exit(), None);
}

#[test]
fn force_quit_asks_first() {
    let (mut app, mut rx) = new_app();
    app.open_power_menu();
    app.handle_key(key(KeyCode::End));
    app.handle_key(key(KeyCode::Enter));
    assert!(matches!(
        app.power_stage(),
        Some(PowerStage::ConfirmForceQuit { .. })
    ));
    assert!(screen_text(&draw(&mut app)).contains("FORCE QUIT"));

    app.handle_key(key(KeyCode::Char('n')));
    assert!(app.power_stage().is_none(), "no goes back to nothing open");
    assert_eq!(app.power_exit(), None);

    app.handle_command("/forcequit");
    app.handle_key(key(KeyCode::Char('y')));
    assert_eq!(app.power_exit(), Some(PowerExit::Force));
    assert!(rx.try_recv().is_err(), "the session is told nothing");
}

#[test]
fn force_quit_during_a_stop_goes_back_to_the_stop() {
    let (mut app, _rx) = new_app();
    app.handle_command("/shutdown");
    app.handle_key(key(KeyCode::Char('f')));
    app.process_command(progress(
        PowerStop::Shutdown,
        StopStage::Checking {
            command: "cargo build --bin aura".into(),
        },
    ));
    app.handle_key(key(KeyCode::Esc));
    assert!(matches!(
        app.power_stage(),
        Some(PowerStage::Stopping {
            stage: StopStage::Checking { .. },
            ..
        })
    ));
}

#[test]
fn progress_moves_the_dialog_through_the_steps() {
    let (mut app, _rx) = new_app();
    app.handle_command("/restart");
    app.process_command(progress(
        PowerStop::Restart,
        StopStage::Stopping { running: 2 },
    ));
    let text = screen_text(&draw(&mut app));
    assert!(text.contains("RESTARTING"), "{text}");
    assert!(text.contains("2 turns still ending"), "{text}");

    app.process_command(progress(
        PowerStop::Restart,
        StopStage::Checking {
            command: "cargo build --bin aura".into(),
        },
    ));
    let text = screen_text(&draw(&mut app));
    assert!(text.contains("Work stopped and saved"), "{text}");
    assert!(text.contains("cargo build --bin aura"), "{text}");
}

#[test]
fn a_stop_that_passes_or_skips_the_check_quits_or_restarts() {
    for (stop, check, exit) in [
        (PowerStop::Shutdown, BuildCheck::Passed, PowerExit::Quit),
        (PowerStop::Shutdown, BuildCheck::Skipped, PowerExit::Quit),
        (PowerStop::Restart, BuildCheck::Passed, PowerExit::Relaunch),
        (PowerStop::Restart, BuildCheck::Skipped, PowerExit::Relaunch),
    ] {
        let (mut app, _rx) = new_app();
        app.process_command(stopped(stop, check));
        assert_eq!(app.power_exit(), Some(exit), "{stop:?}");
    }
}

#[test]
fn a_failed_check_shows_its_errors_and_asks() {
    let (mut app, _rx) = new_app();
    app.handle_command("/restart");
    app.process_command(stopped(PowerStop::Restart, broken()));
    assert_eq!(app.power_exit(), None, "it does not restart into it");
    let text = screen_text(&draw(&mut app));
    assert!(text.contains("BUILD CHECK FAILED"), "{text}");
    assert!(text.contains("cannot find value"), "{text}");
    assert!(text.contains("Quit without restarting"), "{text}");

    app.handle_key(key(KeyCode::Char('q')));
    assert_eq!(app.power_exit(), Some(PowerExit::Quit));

    let (mut app, _rx) = new_app();
    app.process_command(stopped(PowerStop::Shutdown, broken()));
    app.handle_key(key(KeyCode::Char('c')));
    assert_eq!(
        app.power_exit(),
        Some(PowerExit::Relaunch),
        "cancel reopens the build it runs now"
    );
}

#[test]
fn a_session_that_ends_mid_stop_counts_as_stopped() {
    let (mut app, _rx) = new_app();
    app.session_gone();
    assert_eq!(app.power_exit(), None, "no stop, nothing to end");
    app.handle_command("/shutdown");
    app.session_gone();
    assert_eq!(app.power_exit(), Some(PowerExit::Quit));
}

#[test]
fn without_a_session_a_stop_ends_at_once() {
    let mut app = App::new();
    app.handle_command("/restart");
    assert_eq!(app.power_exit(), Some(PowerExit::Relaunch));
}

/// The menu is a popup over the frame, so a front end that draws the
/// panels' title bars keeps the bar it covers; its dialogs are modals,
/// and no popup at all.
#[test]
fn the_menu_is_the_frames_one_popup_and_its_dialogs_none() {
    let (mut app, _rx) = new_app();
    app.open_power_menu();
    let text = screen_text(&draw(&mut app));
    assert!(text.contains("Shut down"), "drawn as before:\n{text}");
    let area = app.power.area.expect("the menu was drawn");
    assert_eq!(app.overlay().areas().collect::<Vec<_>>(), [area]);

    app.handle_key(key(KeyCode::Esc));
    draw(&mut app);
    assert!(app.overlay().is_empty(), "closed, no popup");

    app.handle_command("/shutdown");
    let text = screen_text(&draw(&mut app));
    assert!(text.contains("SHUTTING DOWN"), "{text}");
    assert!(app.overlay().is_empty(), "the stop is a dialog");
    assert_eq!(app.power.area, None);
}
