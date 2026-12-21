use super::inbox::{INBOX_ROOM, MAX_BATCH};
use super::pacing::LONGEST_HOLD;
use super::*;
use crate::shell::keys::Press;
use crate::shell::tests::{stage, Stage};
use aura_ui::events::UiCommand;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::mpsc;
use winit::event::Ime;

fn status(n: usize) -> UiCommand {
    UiCommand::SetStatus(n.to_string())
}

/// The messages in the chat on screen.
fn chat(stage: &Stage) -> Vec<String> {
    let messages = stage.shell.tabs.front().tui.messages();
    messages.iter().map(|m| m.content().to_string()).collect()
}

#[test]
fn frames_are_paced_a_little_under_the_refresh() {
    assert_eq!(pace(60_000), Duration::from_millis(15));
    assert_eq!(pace(144_000), Duration::from_micros(6250));
    assert_eq!(pace(0), pace(REFRESH), "a display that says nothing");
}

/// The window closed while woken for commands it never took: the pump
/// waits for room that never comes, and the session's sends would wait
/// on it in turn. Closing the inbox ends the pump, so they fail at once.
#[tokio::test]
async fn closing_the_inbox_ends_a_pump_the_window_stopped_taking_from() {
    let (tx, rx) = mpsc::channel(8);
    let inbox = Arc::new(Inbox::default());
    let pump = tokio::spawn(pump(rx, Arc::clone(&inbox), |_| true));
    let mut sent = 0;
    loop {
        let send = tx.send(status(sent));
        if tokio::time::timeout(Duration::from_secs(1), send)
            .await
            .is_err()
        {
            break;
        }
        sent += 1;
        assert!(sent <= INBOX_ROOM + 2 * MAX_BATCH, "the inbox has no end");
    }
    assert!(sent >= INBOX_ROOM, "the session was held up only once full");

    inbox.close();

    tokio::time::timeout(Duration::from_secs(10), pump)
        .await
        .expect("the pump ended")
        .unwrap();
    assert!(tx.send(status(0)).await.is_err(), "sends fail at once");
}

#[tokio::test]
async fn commands_wake_the_loop_once_until_they_are_taken() {
    let (tx, rx) = mpsc::channel(8);
    let inbox = Arc::new(Inbox::default());
    let (wakes, ended) = (
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicBool::new(false)),
    );
    let (count, end) = (Arc::clone(&wakes), Arc::clone(&ended));
    let pump = tokio::spawn(pump(rx, Arc::clone(&inbox), move |wake| {
        match wake {
            Wake::Commands => {
                count.fetch_add(1, Ordering::SeqCst);
            }
            _ => end.store(true, Ordering::SeqCst),
        }
        true
    }));

    for n in 0..5 {
        tx.send(status(n)).await.unwrap();
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    assert_eq!(wakes.load(Ordering::SeqCst), 1, "one wake for all five");
    assert_eq!(inbox.take().len(), 5);
    assert!(inbox.take().is_empty());

    tx.send(status(5)).await.unwrap();
    tokio::time::sleep(Duration::from_millis(2)).await;
    assert_eq!(wakes.load(Ordering::SeqCst), 2, "and one for the next");
    assert_eq!(inbox.take().len(), 1);

    drop(tx);
    pump.await.unwrap();
    assert!(ended.load(Ordering::SeqCst));
}

#[tokio::test]
async fn a_full_inbox_holds_the_session_up() {
    let (tx, rx) = mpsc::channel(16);
    let inbox = Arc::new(Inbox::default());
    let pump = tokio::spawn(pump(rx, Arc::clone(&inbox), |_| true));
    let total = INBOX_ROOM + 3 * MAX_BATCH;
    let sender = tokio::spawn(async move {
        for n in 0..total {
            tx.send(status(n)).await.unwrap();
        }
    });

    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!sender.is_finished(), "the session waits for the window");
    let mut taken = 0;
    while taken < total {
        let batch = inbox.take();
        assert!(batch.len() < INBOX_ROOM + MAX_BATCH, "{}", batch.len());
        taken += batch.len();
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert_eq!(taken, total, "nothing is lost");
    sender.await.unwrap();
    pump.await.unwrap();
}

#[tokio::test]
async fn commands_left_for_want_of_time_go_before_the_inbox() {
    let mut stage = stage();
    let (tx, rx) = mpsc::channel(16);
    let inbox = Arc::new(Inbox::default());
    let pump = tokio::spawn(pump(rx, Arc::clone(&inbox), |_| true));
    let mut intake = Intake::new(inbox);
    let reply = |text: &str| UiCommand::AppendText(text.to_string());
    let turn = [
        UiCommand::TurnStarted {
            prompt: Some(aura_ui::events::ShownPrompt::user("go".to_string())),
        },
        UiCommand::StartStreaming,
        reply("one "),
        reply("two"),
    ];
    for command in turn {
        tx.send(command).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(5)).await;

    // With no time to spare one is applied each time. What comes
    // meanwhile stays in the inbox until the rest are applied.
    intake.apply_for(&mut stage.shell, Duration::ZERO);
    assert!(intake.behind());
    tx.send(reply(" three")).await.unwrap();
    tokio::time::sleep(Duration::from_millis(5)).await;
    for _ in 0..3 {
        intake.apply_for(&mut stage.shell, Duration::ZERO);
    }
    assert!(!intake.behind());
    assert_eq!(chat(&stage), ["go", "one two"]);
    intake.apply(&mut stage.shell);
    assert_eq!(chat(&stage), ["go", "one two three"]);

    drop(tx);
    pump.await.unwrap();
}

const PACE: Duration = Duration::from_millis(15);

/// A pacer whose inbox nothing fills.
fn pacer() -> Pacer {
    Pacer::new(Intake::new(Arc::new(Inbox::default())), PACE)
}

/// Showing a frame, for a pacer with no window.
fn shown() -> impl FnOnce(&Scene) -> anyhow::Result<Showing> {
    |_| Ok(Showing::Done(Duration::ZERO))
}

#[test]
fn a_frame_is_asked_for_at_most_once_a_pace() {
    let mut stage = stage();
    let mut pacer = pacer();
    let now = pacer.catch_up(&mut stage.shell);
    assert!(pacer.next(&stage.shell, now, true).1, "the first frame");
    assert!(!pacer.next(&stage.shell, now, true).1, "asked for already");
    let before = Instant::now();
    assert!(pacer.frame(&mut stage.shell, shown()).is_some());
    let after = Instant::now();

    stage.shell.commands([status(1)]);
    let (wake_at, frame) = pacer.next(&stage.shell, before, true);
    assert!(!frame, "too soon after the last");
    assert!(wake_at <= after + PACE, "woken when it is due");
    assert!(
        !pacer.next(&stage.shell, after + PACE, false).1,
        "not ready"
    );
    assert!(pacer.next(&stage.shell, after + PACE, true).1);
}

#[test]
fn a_frame_like_the_one_on_screen_is_shown_only_when_the_screen_lost_it() {
    let mut stage = stage();
    let mut pacer = pacer();
    // A cursor that blinks would tell the frames apart.
    stage.shell.focused(false, Instant::now());
    stage.shell.commands([status(1)]);
    let now = pacer.catch_up(&mut stage.shell);
    assert!(pacer.next(&stage.shell, now, true).1);
    assert!(pacer.frame(&mut stage.shell, shown()).is_some());
    pacer.stale = false;

    let again = |pacer: &mut Pacer, stage: &mut Stage| {
        stage.shell.commands([status(1)]);
        assert!(stage.shell.dirty());
        let later = Instant::now() + PACE;
        assert!(pacer.next(&stage.shell, later, true).1);
        pacer.frame(&mut stage.shell, shown()).is_some()
    };
    assert!(!again(&mut pacer, &mut stage), "the same frame isn't shown");
    pacer.stale = true;
    assert!(again(&mut pacer, &mut stage), "unless the screen lost it");
}

#[test]
fn a_key_is_drawn_within_a_pace() {
    let mut stage = stage();
    let mut pacer = pacer();
    let now = pacer.catch_up(&mut stage.shell);
    assert!(pacer.next(&stage.shell, now, true).1);
    assert!(pacer.frame(&mut stage.shell, shown()).is_some());

    let pressed = Instant::now();
    stage.shell.key_pressed(&Press::typing("a"), pressed);
    let (wake_at, frame) = pacer.next(&stage.shell, pressed, true);
    assert!(frame || wake_at <= pressed + PACE);
}

#[tokio::test]
async fn the_frame_that_shows_a_key_goes_before_the_commands_waiting() {
    let mut stage = stage();
    let (tx, rx) = mpsc::channel(8);
    let inbox = Arc::new(Inbox::default());
    let pump = tokio::spawn(pump(rx, Arc::clone(&inbox), |_| true));
    let mut pacer = Pacer::new(Intake::new(inbox), PACE);
    let now = pacer.catch_up(&mut stage.shell);
    assert!(pacer.next(&stage.shell, now, true).1);
    assert!(pacer.frame(&mut stage.shell, shown()).is_some());
    let said = |text: &str| UiCommand::TurnStarted {
        prompt: Some(aura_ui::events::ShownPrompt::user(text.to_string())),
    };
    // Typed text, as a key's event can't be made outside winit.
    let typed = WindowEvent::Ime(Ime::Commit("a".to_string()));

    tx.send(said("go")).await.unwrap();
    tokio::time::sleep(PACE).await;
    pacer.heard(&typed);
    stage.shell.key_pressed(&Press::typing("a"), Instant::now());
    let now = pacer.catch_up(&mut stage.shell);
    assert!(chat(&stage).is_empty(), "the command waits");
    assert!(pacer.next(&stage.shell, now, true).1, "for the key's frame");
    assert!(pacer.frame(&mut stage.shell, shown()).is_some());
    pacer.catch_up(&mut stage.shell);
    assert_eq!(chat(&stage), ["go"]);

    // Input with no frame between holds them up for a while only.
    tx.send(said("on")).await.unwrap();
    tokio::time::sleep(PACE).await;
    pacer.heard(&typed);
    stage.shell.key_pressed(&Press::typing("b"), Instant::now());
    pacer.catch_up(&mut stage.shell);
    assert_eq!(chat(&stage), ["go"]);
    tokio::time::sleep(LONGEST_HOLD).await;
    pacer.catch_up(&mut stage.shell);
    assert_eq!(chat(&stage), ["go", "on"]);

    drop(tx);
    pump.await.unwrap();
}

#[tokio::test]
async fn the_frame_that_shows_composing_goes_before_the_commands_waiting() {
    let mut stage = stage();
    let (tx, rx) = mpsc::channel(8);
    let inbox = Arc::new(Inbox::default());
    let pump = tokio::spawn(pump(rx, Arc::clone(&inbox), |_| true));
    let mut pacer = Pacer::new(Intake::new(inbox), PACE);
    let now = pacer.catch_up(&mut stage.shell);
    assert!(pacer.next(&stage.shell, now, true).1);
    assert!(pacer.frame(&mut stage.shell, shown()).is_some());

    // X11 and Wayland send no keys while composing: the preedit alone
    // is the input.
    let composing = Ime::Preedit("\u{306b}".to_string(), Some((3, 3)));
    tx.send(UiCommand::TurnStarted {
        prompt: Some(aura_ui::events::ShownPrompt::user("go".to_string())),
    })
    .await
    .unwrap();
    tokio::time::sleep(PACE).await;
    pacer.heard(&WindowEvent::Ime(composing.clone()));
    ime::heard(&mut stage.shell, composing, Instant::now());
    let now = pacer.catch_up(&mut stage.shell);
    assert!(chat(&stage).is_empty(), "the command waits");
    assert!(
        pacer.next(&stage.shell, now, true).1,
        "for the preedit's frame"
    );
    assert!(pacer.frame(&mut stage.shell, shown()).is_some());
    pacer.catch_up(&mut stage.shell);
    assert_eq!(chat(&stage), ["go"]);

    drop(tx);
    pump.await.unwrap();
}

#[tokio::test]
async fn commands_left_for_want_of_time_wake_the_loop_at_once() {
    let mut stage = stage();
    let (tx, rx) = mpsc::channel(MAX_BATCH);
    let inbox = Arc::new(Inbox::default());
    let pump = tokio::spawn(pump(rx, Arc::clone(&inbox), |_| true));
    let turn = [
        UiCommand::TurnStarted { prompt: None },
        UiCommand::StartStreaming,
        UiCommand::AppendText("word ".to_string()),
    ];
    for command in turn {
        tx.send(command).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(20)).await;

    // With no time to spare one is applied, whatever the machine's speed.
    let mut intake = Intake::new(inbox);
    intake.apply_for(&mut stage.shell, Duration::ZERO);
    assert!(intake.behind());
    let mut pacer = Pacer::new(intake, PACE);
    let now = Instant::now();
    let (wake_at, _) = pacer.next(&stage.shell, now, true);
    assert_eq!(wake_at, now);

    drop(tx);
    pump.await.unwrap();
}

#[test]
fn hidden_streams_keep_the_final_text_without_frames_until_reveal() {
    let mut stage = stage();
    let mut pacing = pacer();
    let now = pacing.catch_up(&mut stage.shell);
    assert!(pacing.next(&stage.shell, now, true).1);
    pacing.occluded(true);
    assert!(pacing.frame(&mut stage.shell, shown()).is_none());
    stage.shell.commands([
        UiCommand::TurnStarted {
            prompt: Some(aura_ui::events::ShownPrompt::user("go")),
        },
        UiCommand::StartStreaming,
    ]);
    for _ in 0..100 {
        stage.shell.commands([UiCommand::AppendText("abc".into())]);
        let now = pacing.catch_up(&mut stage.shell);
        assert!(!pacing.next(&stage.shell, now, true).1);
    }
    pacing.occluded(false);
    assert!(!pacing.next(&stage.shell, now, false).1);
    assert!(pacing.next(&stage.shell, now, true).1);
    assert!(!pacing.next(&stage.shell, now, true).1);
    assert!(pacing.frame(&mut stage.shell, shown()).is_some());
    assert_eq!(chat(&stage), ["go".to_owned(), "abc".repeat(100)]);
}
