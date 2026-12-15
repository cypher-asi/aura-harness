//! The loop's end ([`crate::event_loop::wind_down`]): a turn that never
//! ends can't hold it past its graces, and the inbox is saved all the
//! same, as it stood with the turns still under way.

use super::*;
use crate::event_loop::inbox as owed;
use crate::event_loop::power_stop::LoopEnd;
use crate::event_loop::subagents::lock;
use crate::event_loop::turns::{Prompt, Request, Work};
use crate::event_loop::wind_down::{wind_down, Ending};

#[tokio::test(start_paused = true)]
async fn a_turn_that_never_ends_cannot_hold_the_quit_past_its_graces() {
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let first = fixture.first;
    let mut state = loop_state(&fixture, &mut b);
    let _ = owed::restore_saved(&mut state).await;
    let work = Work::Prompt {
        prompt: Prompt::inbox("waiting at quit".to_string(), Request::New),
        shown: false,
    };
    state.queued.push_back(first, work);
    // A turn that never reports its end.
    state.in_flight += 1;
    let quit = CancellationToken::new();
    let started = tokio::time::Instant::now();

    let ending = Ending {
        end: LoopEnd::Quit,
        done_rx: &mut done,
        quit: &quit,
        publisher: None,
    };
    wind_down(&mut state, ending).await;

    let took = started.elapsed();
    assert!(took >= SHUTDOWN_GRACE, "the turn got its grace: {took:?}");
    assert!(
        took <= SHUTDOWN_GRACE + SAVE_GRACE,
        "nothing waited past the graces: {took:?}"
    );
    let path = lock(&state.hub.registry).data_dir().join(owed::SAVED_FILE);
    let saved = std::fs::read_to_string(path).expect("the inbox was saved");
    assert!(
        saved.contains("waiting at quit"),
        "saved as it stood before the turns were stopped: {saved}"
    );
}
