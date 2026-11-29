//! The UI side of the load harness: the real terminal `App`, frame loop
//! and renderer on a test screen, on a thread of their own. The user
//! types into the input box every [`KEY_EVERY`]; each key is timed from
//! when it arrives to the end of the frame that shows it.

use super::measure::ByKind;
use aura_ui::{UiCommand, UiEvent};
use aura_ui_terminal::frames::{self, Screen};
use aura_ui_terminal::{render, App, Theme};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{backend::TestBackend, Terminal};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// The test screen.
const SCREEN: (u16, u16) = (200, 60);
/// The width the screen narrows to and back when the run resizes it.
const NARROW: u16 = 160;
/// How often the screen is resized, when the run resizes it.
const RESIZE_EVERY: Duration = Duration::from_secs(1);
/// Time between keys typed into the input box: not a whole number of
/// frames, so keys arrive at every point of a frame.
const KEY_EVERY: Duration = Duration::from_millis(37);
/// Keys typed before as many backspaces take them out again.
const TYPED: usize = 20;
/// Rounds of the frame loop between scrolls of the chat.
const SCROLL_ROUNDS: u64 = 20;

/// What the UI thread measured.
#[derive(Default)]
pub(super) struct UiStats {
    /// Time to apply each command, by kind
    pub(super) commands: ByKind,
    /// Time to draw each frame
    pub(super) frames: Vec<Duration>,
    /// Time from a key's arrival to the end of the frame showing it
    pub(super) keys: Vec<Duration>,
    /// Commands waiting each round of the frame loop
    pub(super) depths: Vec<usize>,
    /// Longest the UI thread went without looking for input
    pub(super) longest_gap: Duration,
}

/// What the UI thread runs with, handed over once the app is set up.
pub(super) struct UiStart {
    pub(super) commands: mpsc::Receiver<UiCommand>,
    pub(super) events: mpsc::Sender<UiEvent>,
    pub(super) stop: Arc<AtomicBool>,
    pub(super) measuring: Arc<AtomicBool>,
    pub(super) resize: bool,
    /// Run on a thread of its own at the UI's priority, until `stop`
    pub(super) beside: Box<dyn FnOnce() + Send>,
}

/// Start the UI thread, which runs once handed its [`UiStart`]. Started
/// from a thread at the UI's priority, it runs at that priority, as the
/// app's UI thread does above the agents.
pub(super) fn spawn() -> (
    std::sync::mpsc::Sender<UiStart>,
    std::thread::JoinHandle<UiStats>,
) {
    let (start_tx, start_rx) = std::sync::mpsc::channel::<UiStart>();
    let ui = std::thread::spawn(move || match start_rx.recv() {
        Ok(start) => run(start),
        Err(_) => UiStats::default(),
    });
    (start_tx, ui)
}

/// Run the UI until `start.stop`.
fn run(start: UiStart) -> UiStats {
    let beside = std::thread::spawn(start.beside);
    // After the user's thread starts, so only the UI and the highlighting
    // and layout threads it starts later are kept to the CPUs asked for.
    super::cpus::pin_from_env();
    let mut app = App::new()
        .with_event_sender(start.events)
        .with_command_receiver(start.commands);
    app.time_commands(kind_of);
    let now = Instant::now();
    let mut screen = TestScreen {
        terminal: Terminal::new(TestBackend::new(SCREEN.0, SCREEN.1)).unwrap(),
        theme: Theme::cyber(),
        stats: UiStats::default(),
        stop: start.stop,
        measuring: start.measuring,
        next_key: now + KEY_EVERY,
        typed: 0,
        unshown: None,
        polled: now,
        rounds: 0,
        next_resize: start.resize.then(|| now + RESIZE_EVERY),
    };
    frames::run(&mut screen, &mut app).unwrap();
    beside.join().unwrap();
    screen.stats
}

/// A test screen the user types into.
struct TestScreen {
    terminal: Terminal<TestBackend>,
    theme: Theme,
    stats: UiStats,
    stop: Arc<AtomicBool>,
    measuring: Arc<AtomicBool>,
    /// When the next key arrives
    next_key: Instant,
    /// Keys typed in this round of typing and taking out
    typed: usize,
    /// When the oldest key not yet on screen arrived
    unshown: Option<Instant>,
    /// When the frame loop last looked for input
    polled: Instant,
    /// Rounds of the frame loop so far
    rounds: u64,
    /// When the screen is next resized, if the run resizes it
    next_resize: Option<Instant>,
}

impl TestScreen {
    fn measuring(&self) -> bool {
        self.measuring.load(Ordering::Relaxed)
    }

    /// The next key: letters, then as many backspaces.
    fn next_key(&mut self) -> KeyEvent {
        let code = if self.typed < TYPED {
            let letter = b'a' + u8::try_from(self.typed % 26).unwrap_or(0);
            KeyCode::Char(char::from(letter))
        } else {
            KeyCode::Backspace
        };
        self.typed = (self.typed + 1) % (2 * TYPED);
        KeyEvent::from(code)
    }
}

impl Screen for TestScreen {
    fn before_frame(&mut self, app: &mut App) -> io::Result<bool> {
        let times = app.take_command_times();
        if self.measuring() {
            for (kind, took) in times {
                self.stats.commands.add(kind, took);
            }
            self.stats.depths.push(app.commands_waiting());
        }
        // The user scrolls the chat now and then.
        self.rounds += 1;
        if self.rounds % SCROLL_ROUNDS == 0 {
            app.scroll_up(3);
            app.request_redraw();
        } else if self.rounds % SCROLL_ROUNDS == SCROLL_ROUNDS / 2 {
            app.scroll_down(3);
            app.request_redraw();
        }
        Ok(false)
    }

    fn resized(&mut self) -> io::Result<bool> {
        let Some(at) = self.next_resize.filter(|at| Instant::now() >= *at) else {
            return Ok(false);
        };
        self.next_resize = Some(at + RESIZE_EVERY);
        let width = self.terminal.backend().buffer().area.width;
        let width = if width == SCREEN.0 { NARROW } else { SCREEN.0 };
        self.terminal.backend_mut().resize(width, SCREEN.1);
        Ok(true)
    }

    fn draw(&mut self, app: &mut App) -> io::Result<()> {
        let started = Instant::now();
        let theme = &self.theme;
        self.terminal
            .draw(|frame| render(frame, app, theme))
            .map_err(io::Error::other)?;
        let shown = self.unshown.take();
        if self.measuring() {
            self.stats.frames.push(started.elapsed());
            if let Some(arrived) = shown {
                self.stats.keys.push(arrived.elapsed());
            }
        }
        Ok(())
    }

    fn poll(&mut self, timeout: Duration) -> io::Result<bool> {
        let now = Instant::now();
        if self.measuring() {
            self.stats.longest_gap = self.stats.longest_gap.max(now - self.polled);
        }
        if self.stop.load(Ordering::Relaxed) {
            return Ok(true);
        }
        let key_waiting = self.next_key <= now + timeout;
        let wake = if key_waiting {
            self.next_key
        } else {
            now + timeout
        };
        std::thread::sleep(wake.saturating_duration_since(now));
        self.polled = Instant::now();
        Ok(key_waiting)
    }

    fn handle_input(&mut self, app: &mut App) -> io::Result<bool> {
        if self.stop.load(Ordering::Relaxed) {
            return Ok(true);
        }
        let key = self.next_key();
        app.handle_key(key);
        self.unshown.get_or_insert(self.next_key);
        self.next_key += KEY_EVERY;
        Ok(false)
    }
}

/// A short name for `command`'s kind: its variant, and the variant
/// within for a command for one agent.
fn kind_of(command: &UiCommand) -> &'static str {
    if let UiCommand::ForAgent { command, .. } = command {
        return intern(&format!("agent:{}", variant(command)));
    }
    intern(&variant(command))
}

/// The variant name `command`'s `Debug` starts with, read no further
/// than its first 40 characters.
fn variant(command: &UiCommand) -> String {
    struct Head(String);
    impl std::fmt::Write for Head {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.0.push_str(s);
            if self.0.len() >= 40 {
                return Err(std::fmt::Error);
            }
            Ok(())
        }
    }
    let mut head = Head(String::new());
    let _ = std::fmt::write(&mut head, format_args!("{command:?}"));
    head.0
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// `name` as a `'static` string, each name leaked once.
fn intern(name: &str) -> &'static str {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};
    static NAMES: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut names = NAMES.get_or_init(Mutex::default).lock().unwrap();
    if let Some(known) = names.get(name) {
        return known;
    }
    let leaked: &'static str = Box::leak(name.to_string().into_boxed_str());
    names.insert(leaked);
    leaked
}
