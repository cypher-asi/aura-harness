use super::*;
use crate::events::UiCommand;
use crate::pace::AnimationPace;
use crossterm::event::KeyEvent;
use std::time::Instant;
use tokio::sync::mpsc;

#[test]
fn test_key_result() {
    let result = KeyResult::continue_running();
    assert!(!result.should_quit());

    let result = KeyResult::quit();
    assert!(result.should_quit());
}

#[test]
fn kitty_control_letters_map_back_to_their_legacy_keys() {
    let ctrl = KeyModifiers::CONTROL;
    let cases = [
        (
            (KeyCode::Char('['), ctrl),
            (KeyCode::Esc, KeyModifiers::NONE),
        ),
        (
            (KeyCode::Char('m'), ctrl),
            (KeyCode::Enter, KeyModifiers::NONE),
        ),
        (
            (KeyCode::Char('i'), ctrl),
            (KeyCode::Tab, KeyModifiers::NONE),
        ),
        // Anything else, or with more than Control held, is left alone.
        ((KeyCode::Char('j'), ctrl), (KeyCode::Char('j'), ctrl)),
        (
            (KeyCode::Char('m'), ctrl | KeyModifiers::SHIFT),
            (KeyCode::Char('m'), ctrl | KeyModifiers::SHIFT),
        ),
        (
            (KeyCode::Char('i'), ctrl | KeyModifiers::ALT),
            (KeyCode::Char('i'), ctrl | KeyModifiers::ALT),
        ),
        (
            (KeyCode::Char('m'), KeyModifiers::NONE),
            (KeyCode::Char('m'), KeyModifiers::NONE),
        ),
        ((KeyCode::Esc, ctrl), (KeyCode::Esc, ctrl)),
    ];
    for ((code, modifiers), (want_code, want_modifiers)) in cases {
        let key = legacy_control_key(KeyEvent::new(code, modifiers));
        assert_eq!(
            (key.code, key.modifiers),
            (want_code, want_modifiers),
            "{code:?} {modifiers:?}"
        );
        assert_eq!(key.kind, KeyEventKind::Press);
    }
}

#[test]
fn frames_come_every_16_ms_and_space_out_when_they_take_long() {
    let now = Instant::now();
    let ms = Duration::from_millis;
    let pace = |took| frames::Pace {
        ticked: now,
        drawn: Some(now),
        took,
        min_frame: frames::Pacing::default().min_frame,
    };
    assert_eq!(pace(ms(1)).next_frame(), now + ms(16));
    assert_eq!(pace(ms(20)).next_frame(), now + ms(40));
    let capped = frames::Pace {
        min_frame: ms(50),
        ..pace(ms(1))
    };
    assert_eq!(
        capped.next_frame(),
        now + ms(50),
        "no sooner than the least given"
    );
    assert_eq!(
        frames::Pace {
            took: ms(30),
            ..capped
        }
        .next_frame(),
        now + ms(60)
    );
    assert_eq!(
        pace(ms(1)).next_tick(),
        now + ms(50),
        "ticks keep their pace"
    );
    let first = frames::Pace {
        drawn: None,
        ..pace(ms(1))
    };
    assert!(
        first.next_frame() <= Instant::now(),
        "the first frame is due at once"
    );
}

/// What a [`Scripted`] screen saw, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seen {
    /// A key, and the agents' commands waiting once it sent one
    Key { waiting: usize },
    /// A frame, the agents' commands waiting, and the animations' step
    Frame { waiting: usize, step: usize },
}

/// What a [`Scripted`] screen did last.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Since {
    Frame,
    Looked,
    Key,
}

/// A screen whose input is `keys` key presses, one a frame, each taking
/// `key_takes` and sending the agents' command as it is handled.
struct Scripted {
    keys: usize,
    key_takes: Duration,
    /// Whether a key waits as soon as a frame is drawn, leaving no wait
    /// between frames; otherwise it comes the second time input is looked
    /// for, after the commands waiting were taken.
    flood: bool,
    commands: mpsc::Sender<UiCommand>,
    since: Since,
    seen: Vec<Seen>,
}

impl Scripted {
    fn new(keys: usize, key_takes: Duration, flood: bool) -> (Self, App) {
        let (commands, rx) = mpsc::channel(64);
        let screen = Self {
            keys,
            key_takes,
            flood,
            commands,
            since: Since::Frame,
            seen: Vec::new(),
        };
        (screen, App::new().with_command_receiver(rx))
    }
}

impl frames::Screen for Scripted {
    fn before_frame(&mut self, _app: &mut App) -> io::Result<bool> {
        Ok(false)
    }

    fn resized(&mut self) -> io::Result<bool> {
        Ok(false)
    }

    fn draw(&mut self, app: &mut App) -> io::Result<()> {
        self.seen.push(Seen::Frame {
            waiting: app.commands_waiting(),
            step: app.animation_frame(),
        });
        self.since = Since::Frame;
        Ok(())
    }

    fn poll(&mut self, _timeout: Duration) -> io::Result<bool> {
        let waiting = match self.since {
            Since::Key => false,
            Since::Frame if !self.flood => {
                self.since = Since::Looked;
                false
            }
            Since::Frame | Since::Looked => true,
        };
        Ok(waiting)
    }

    fn handle_input(&mut self, app: &mut App) -> io::Result<bool> {
        if self.keys == 0 {
            return Ok(true);
        }
        self.keys -= 1;
        self.since = Since::Key;
        std::thread::sleep(self.key_takes);
        let status = UiCommand::SetStatus(self.keys.to_string());
        assert!(self.commands.try_send(status).is_ok());
        self.seen.push(Seen::Key {
            waiting: app.commands_waiting(),
        });
        Ok(false)
    }
}

#[test]
fn the_frame_after_a_key_comes_before_the_agents_commands() {
    let (mut screen, mut app) = Scripted::new(5, Duration::ZERO, false);
    // A notification steps the animations every tick.
    let notice = UiCommand::ShowSuccess("saved".to_string());
    assert!(screen.commands.try_send(notice).is_ok());
    let pacing = frames::Pacing {
        animation: Some(AnimationPace::Twice),
        ..frames::Pacing::default()
    };
    frames::run_with(&mut screen, &mut app, pacing).unwrap();

    let seen = &screen.seen;
    assert!(
        matches!(seen.first(), Some(Seen::Frame { waiting: 0, .. })),
        "the first tick takes the commands waiting: {seen:?}"
    );
    let mut keys = 0;
    for three in seen.windows(3) {
        if let [Seen::Frame { step, .. }, Seen::Key { waiting }, after] = *three {
            keys += 1;
            assert!(waiting > 0, "{seen:?}");
            // The key's own command still waits, and the one tick between
            // stepped the animations twice, at full pace with no frame
            // between the steps.
            assert_eq!(
                after,
                Seen::Frame {
                    waiting,
                    step: step + 2
                },
                "{seen:?}"
            );
        }
    }
    assert_eq!(keys, 5, "{seen:?}");
}

#[test]
fn under_a_flood_of_keys_the_agents_commands_are_taken_every_tick() {
    // Each key takes 30 ms and the next waits at once, so only the tick
    // after a key takes the commands, once they have waited a tick of
    // 50 ms: two keys at most.
    let (mut screen, mut app) = Scripted::new(8, Duration::from_millis(30), true);
    frames::run(&mut screen, &mut app).unwrap();

    let waiting: Vec<usize> = (screen.seen.iter())
        .filter_map(|seen| match *seen {
            Seen::Key { waiting } => Some(waiting),
            Seen::Frame { .. } => None,
        })
        .collect();
    assert_eq!(waiting.len(), 8);
    assert!(waiting.iter().all(|&n| n <= 2), "{waiting:?}");
}
