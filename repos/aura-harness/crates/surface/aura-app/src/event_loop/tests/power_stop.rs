//! The power menu's stop: work stops at a safe point before the build is
//! checked, and the UI hears each step in order.

use super::*;
use crate::event_loop::power_stop::{check_build, stop_work, LoopEnd};
use aura_ui::events::{BuildCheck, PowerProgress, PowerStop, StopStage};
use std::sync::atomic::{AtomicBool, Ordering};

/// The power stops the UI was sent, in order.
fn stages(commands: &mut mpsc::Receiver<UiCommand>) -> Vec<StopStage> {
    drain(commands)
        .into_iter()
        .filter_map(|(_, command)| match command {
            UiCommand::PowerProgress(PowerProgress { stop, stage }) => {
                assert_eq!(stop, PowerStop::Restart);
                Some(stage)
            }
            _ => None,
        })
        .collect()
}

/// A Restart with a slow turn running: the stop cancels it, waits for it
/// to save its session, and only then checks the build, so the check
/// never races half-written work; the UI hears `Stopping` with the turn
/// running, then `Stopping` with none, `Checking` and `Stopped`.
#[tokio::test]
async fn a_power_stop_ends_the_running_turn_before_it_checks_the_build() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let checkpoints = fixture.hub.factory.checkpoints.clone().unwrap();
    let mut state = loop_state(&fixture, &mut b);
    handle_ui_event(&mut state, message(first, "slow job", true), &links).await;
    assert!(state.hub.is_running(first));
    let _ = drain(&mut commands);

    let quit = CancellationToken::new();
    let unfinished = stop_work(&mut state, &mut done, &quit, PowerStop::Restart).await;
    assert!(
        quit.is_cancelled(),
        "the session's services were told to quit"
    );
    assert_eq!(unfinished, 0, "the turn ended within the grace");

    let saved_first = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&saved_first);
    let check = async move {
        let saved = checkpoints.load_current(first).is_some();
        seen.store(saved, Ordering::SeqCst);
        BuildCheck::Passed
    };
    let build = Some(("cargo build --bin aura".to_string(), check));
    let check = check_build(state.commands, PowerStop::Restart, unfinished, build).await;

    assert_eq!(check, BuildCheck::Passed);
    assert!(
        saved_first.load(Ordering::SeqCst),
        "the turn had ended and saved its session when the check ran"
    );
    assert_eq!(
        stages(&mut commands),
        [
            StopStage::Stopping { running: 1 },
            StopStage::Stopping { running: 0 },
            StopStage::Checking {
                command: "cargo build --bin aura".into()
            },
            StopStage::Stopped {
                unfinished: 0,
                check: BuildCheck::Passed
            },
        ]
    );
}

/// Outside a source checkout there is no check: the stop goes straight
/// to `Stopped` with the check skipped.
#[tokio::test]
async fn a_power_stop_without_a_checkout_skips_the_check() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let state = loop_state(&fixture, &mut b);
    let none: Option<(String, std::future::Ready<BuildCheck>)> = None;

    let check = check_build(state.commands, PowerStop::Restart, 0, none).await;

    assert_eq!(check, BuildCheck::Skipped);
    assert_eq!(
        stages(&mut commands),
        [StopStage::Stopped {
            unfinished: 0,
            check: BuildCheck::Skipped
        }]
    );
}

/// The event that starts it ends the loop as a power stop, not a quit.
#[tokio::test]
async fn the_power_stop_event_ends_the_loop_as_a_power_stop() {
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let event = UiEvent::PowerStop(PowerStop::Shutdown);
    assert_eq!(
        handle_ui_event(&mut state, event, &links).await,
        Some(LoopEnd::Power(PowerStop::Shutdown))
    );
    assert_eq!(
        handle_ui_event(&mut state, UiEvent::Quit, &links).await,
        Some(LoopEnd::Quit)
    );
}
