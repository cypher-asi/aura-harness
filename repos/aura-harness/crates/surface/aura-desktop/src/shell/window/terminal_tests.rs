//! The TERMINAL tab's shell through the window's own loop, as winit runs
//! it but with no window: the session's commands come through the pump
//! and the inbox, a shell's wakes through [`terminal_waker`], and frames
//! are paced as for a 60 Hz display. What it takes for typing and output
//! to reach a frame, idle and while a swarm streams:
//! `cargo test --release -p aura-desktop -- --ignored --nocapture terminal_loop_timings`.

use super::inbox::{pump, Inbox, Intake};
use super::pacing::Pacer;
use super::{terminal_waker, Wake};
use crate::shell::bench::terminal::{attach, printed};
use crate::shell::bench::{swarm_agents, swarm_second};
use crate::shell::keys::Press;
use crate::shell::screen::Showing;
use crate::shell::snapshot::report;
use crate::shell::tests::{stage, Stage};
use aura_exec_pty::{Session, SessionEvents};
use aura_ui::events::{TerminalUpdate, UiCommand};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc as std_mpsc, Arc};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use winit::keyboard::NamedKey;

/// A 60 Hz display's pace.
const PACE: Duration = Duration::from_millis(15);
/// The session's command channel, as the app makes it.
const UI_COMMANDS: usize = 4096;
const PATIENCE: Duration = Duration::from_secs(60);

/// How a shell's changes reach the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Path {
    /// As a command in the session's channel, behind the agents' own
    Commands,
    /// Through the window's waker, straight to its loop
    Waker,
}

/// The event loop's side of a shell: a change goes out as a command, as
/// `aura-app`'s live terminals send it.
struct ToCommands(mpsc::Sender<UiCommand>);

impl SessionEvents for ToCommands {
    fn changed(&self) {
        let _ = self
            .0
            .blocking_send(UiCommand::Terminal(TerminalUpdate::Changed));
    }
}

struct Window {
    stage: Stage,
    pacer: Pacer,
    wakes: std_mpsc::Receiver<Wake>,
    commands: mpsc::Sender<UiCommand>,
    inbox: Arc<Inbox>,
    _session: Session,
    _dir: tempfile::TempDir,
    /// When each frame was drawn, and what drawing it took
    drawn: Vec<(Instant, Duration)>,
    /// Wakes from a shell heard
    terminal_wakes: usize,
}

impl Window {
    /// A window on agent `a1`'s TERMINAL tab, its shell's changes coming
    /// by `path`. With `pumped` false nothing takes the session's
    /// commands: a window whose inbox is stuck behind a flood.
    fn open(path: Path, pumped: bool) -> Self {
        let mut stage = stage();
        let (wake_tx, wakes) = std_mpsc::channel();
        let (commands, commands_rx) = mpsc::channel(UI_COMMANDS);
        let inbox = Arc::new(Inbox::default());
        if pumped {
            let (inbox, wake_tx) = (Arc::clone(&inbox), wake_tx.clone());
            std::thread::spawn(move || {
                futures::executor::block_on(pump(commands_rx, inbox, move |wake| {
                    wake_tx.send(wake).is_ok()
                }));
            });
        } else {
            std::mem::forget(commands_rx);
        }
        let (session, dir) = attach(&mut stage, Arc::new(ToCommands(commands.clone())));
        if path == Path::Waker {
            let waker = terminal_waker(move |wake| wake_tx.send(wake).is_ok());
            stage.shell.set_terminal_waker(&waker);
        }
        let mut window = Self {
            stage,
            pacer: Pacer::new(Intake::new(Arc::clone(&inbox)), PACE),
            wakes,
            commands,
            inbox,
            _session: session,
            _dir: dir,
            drawn: Vec::new(),
            terminal_wakes: 0,
        };
        window.run_until(|text| text.contains("$ "));
        window
    }

    /// One turn of the loop: commands applied, then a frame when one is
    /// due, else a sleep until a wake or the shell's next deadline.
    fn turn(&mut self) -> bool {
        let now = self.pacer.catch_up(&mut self.stage.shell);
        let (wake_at, frame) = self.pacer.next(&self.stage.shell, now, true);
        if frame {
            let started = Instant::now();
            let shown = |_: &crate::scene::Scene| Ok(Showing::Done(Duration::ZERO));
            self.pacer.frame(&mut self.stage.shell, shown);
            self.drawn.push((Instant::now(), started.elapsed()));
            return true;
        }
        let wait = wake_at.saturating_duration_since(Instant::now());
        if let Ok(wake) = self.wakes.recv_timeout(wait) {
            self.heard(&wake);
            while let Ok(wake) = self.wakes.try_recv() {
                self.heard(&wake);
            }
        }
        false
    }

    fn heard(&mut self, wake: &Wake) {
        if matches!(wake, Wake::Terminal) {
            self.terminal_wakes += 1;
            self.stage.shell.terminal_changed();
        }
    }

    /// Run the loop until a frame shows text that satisfies `done`.
    /// Returns how long that took.
    fn run_until(&mut self, done: impl Fn(&str) -> bool) -> Duration {
        let started = Instant::now();
        loop {
            if self.turn() && done(&self.stage.shell.text()) {
                return started.elapsed();
            }
            assert!(
                started.elapsed() < PATIENCE,
                "never got there:\n{}",
                self.stage.shell.text()
            );
        }
    }

    /// Type `text` as keys, `\r` as Enter.
    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            let mut buffer = [0; 4];
            let key = match c {
                '\r' => Press::of(NamedKey::Enter),
                c => Press::typing(c.encode_utf8(&mut buffer)),
            };
            self.stage.shell.key_pressed(&key, Instant::now());
        }
    }

    /// The longest time between two frames drawn since frame `from`.
    fn longest_gap(&self, from: usize) -> Duration {
        let drawn = self.drawn.get(from..).unwrap_or_default();
        drawn
            .windows(2)
            .map(|pair| pair[1].0.duration_since(pair[0].0))
            .max()
            .unwrap_or_default()
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.inbox.close();
    }
}

/// A swarm streaming into the session's channel, as many commands a
/// second as the swarm benchmark's second holds, until dropped.
struct Swarm(Arc<AtomicBool>);

impl Swarm {
    fn start(window: &mut Window) -> Self {
        window
            .stage
            .shell
            .commands([UiCommand::SetAgents(swarm_agents())]);
        let stop = Arc::new(AtomicBool::new(false));
        let (commands, stopped) = (window.commands.clone(), Arc::clone(&stop));
        let second = swarm_second();
        std::thread::spawn(move || {
            // A hundredth of the second every 10 ms.
            for slice in second.chunks(second.len() / 100).cycle() {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                for command in slice {
                    if commands.blocking_send(command.clone()).is_err() {
                        return;
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        Self(stop)
    }
}

impl Drop for Swarm {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// The session's commands are stuck: nothing takes them, and its channel
/// is full. A shell's output still wakes the window and is drawn, and
/// the shell's parser never waits on the channel.
#[test]
fn a_shells_output_reaches_the_window_past_a_stuck_inbox() {
    let mut window = Window::open(Path::Waker, false);
    while window
        .commands
        .try_send(UiCommand::SetStatus("busy".into()))
        .is_ok()
    {}
    let wakes = window.terminal_wakes;
    let drawn = window.drawn.len();
    // Long after the frame that shows the line typed.
    window.type_text("sleep 0.2; printf 'past%s\\n' ' the flood'\r");
    window.run_until(|text| text.contains("past the flood"));
    assert!(window.terminal_wakes > wakes, "the shell woke the window");
    assert!(window.drawn.len() > drawn);
}

/// A shell's change asks for a frame the moment it is heard, as a key
/// does, not on a timer: once the pace since the last frame has passed,
/// the next turn of the loop draws it.
///
/// A wake from before the write may still be waiting: one whose change a
/// frame drew before the wake was heard, as the window's first frame
/// does when the prompt comes before it. Hearing that one finds nothing
/// to draw and asks for nothing, as it should; the write's own wake
/// follows it, since the frame that drew the old change cleared the
/// session's flag.
#[test]
fn a_shells_change_asks_for_a_frame_at_once() {
    let mut window = Window::open(Path::Waker, false);
    window.stage.shell.dirty = false;
    window
        .stage
        .shell
        .tabs
        .front()
        .tui
        .live_terminal()
        .expect("the shell shows")
        .write(b"echo hi\r")
        .unwrap();
    let deadline = Instant::now() + PATIENCE;
    while !window.stage.shell.dirty {
        let left = deadline.saturating_duration_since(Instant::now());
        let wake = window
            .wakes
            .recv_timeout(left)
            .expect("a wake that asks for the frame");
        assert!(matches!(wake, Wake::Terminal), "the shell's own");
        window.heard(&wake);
    }
    assert!(window.stage.shell.dirty(), "the frame is asked for");
    let later = Instant::now() + PACE;
    let (_, frame) = window.pacer.next(&window.stage.shell, later, true);
    assert!(frame, "and drawn as soon as the pace allows");
}

/// Heavy output through the whole window: it finishes well inside its
/// budget and frames keep coming meanwhile. The bounds only catch a
/// terminal gone badly slow; debug builds on a busy machine are far
/// slower than a release build (see `docs/terminal.md` for the numbers).
#[test]
fn heavy_output_keeps_frames_coming_and_finishes_in_budget() {
    let mut window = Window::open(Path::Waker, true);
    let from = window.drawn.len();
    window.type_text("yes | head -n 200000; echo DONE\r");
    let took = window.run_until(|text| printed(text, "DONE"));
    let gap = window.longest_gap(from);
    eprintln!(
        "yes | head -n 200000 through the window: {took:?}, {} frames, longest gap {gap:?}",
        window.drawn.len() - from
    );
    assert!(took < Duration::from_secs(20), "{took:?}");
    assert!(gap < Duration::from_secs(2), "frames stalled for {gap:?}");
}

/// What typing and output take to reach a frame by `path`, with a swarm
/// streaming or not.
fn time_path(path: Path, swarm: bool) {
    let mut window = Window::open(path, true);
    let _swarm = swarm.then(|| Swarm::start(&mut window));
    let mut keys = Vec::new();
    for n in 1..=20 {
        window.type_text("x");
        let want = format!("$ {}", "x".repeat(n));
        keys.push(window.run_until(|text| text.contains(&want)));
    }
    // Enter runs what was typed: `x`, not found.
    window.type_text("\r");
    window.run_until(|text| text.contains("not found"));
    println!("{path:?}, swarm {swarm}:");
    report("  key to its echo drawn", &mut keys);
    let mut runs = Vec::new();
    for run in 0..5 {
        let marker = format!("DONE{run}");
        window.type_text(&format!("ls -la /usr/lib; echo {marker}\r"));
        runs.push(window.run_until(|text| printed(text, &marker)));
    }
    report("  ls -la /usr/lib to its last line drawn", &mut runs);
    let from = window.drawn.len();
    window.type_text("yes | head -n 200000; echo YES\r");
    let took = window.run_until(|text| printed(text, "YES"));
    let mut costs: Vec<Duration> = window.drawn[from..].iter().map(|d| d.1).collect();
    println!(
        "  yes | head -n 200000: {:.1} ms, {} frames, longest gap {:.1} ms",
        took.as_secs_f64() * 1e3,
        costs.len(),
        window.longest_gap(from).as_secs_f64() * 1e3
    );
    report("  frame", &mut costs);
}

#[test]
#[ignore = "benchmark"]
fn terminal_loop_timings() {
    for swarm in [false, true] {
        for path in [Path::Commands, Path::Waker] {
            time_path(path, swarm);
        }
    }
}
