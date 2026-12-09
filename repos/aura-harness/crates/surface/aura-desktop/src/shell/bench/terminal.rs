//! The TERMINAL tab with a real shell in the window, timed:
//! `cargo test --release -p aura-desktop -- --ignored --nocapture terminal_timings`.

use super::super::tests::{stage, Stage};
use super::report;
use crate::geom::Size as Size2;
use crate::raster;
use crate::text;
use aura_exec_pty::{Session, SessionConfig, SessionEvents, Size};
use aura_ui::events::{TerminalRequest, TerminalUpdate, UiCommand, UiEvent};
use aura_ui_terminal::{ChatTab, PaneTab};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(30);

struct Changed(Mutex<mpsc::Sender<()>>);

impl SessionEvents for Changed {
    fn changed(&self) {
        let _ = self.0.lock().map(|tx| tx.send(()));
    }
}

pub(crate) struct Live {
    pub stage: Stage,
    pub changes: mpsc::Receiver<()>,
    pub session: Session,
    _dir: tempfile::TempDir,
    /// Whether frames are also rasterized on the CPU, into `pixels`
    pub raster: bool,
    pixels: Vec<u8>,
}

/// A window showing agent `a1`'s TERMINAL tab with `/bin/sh` in it.
pub(crate) fn open() -> Live {
    let mut stage = stage();
    let (tx, changes) = mpsc::channel();
    let (session, dir) = attach(&mut stage, Arc::new(Changed(Mutex::new(tx))));
    let mut live = Live {
        stage,
        changes,
        session,
        _dir: dir,
        raster: false,
        pixels: Vec::new(),
    };
    live.run_until(|text| text.contains("$ "));
    live
}

/// Show agent `a1`'s TERMINAL tab in `stage`'s window and attach it a
/// `/bin/sh` that tells `events`, as the event loop does; the folder it
/// runs in goes with it.
pub(crate) fn attach(
    stage: &mut Stage,
    events: Arc<dyn SessionEvents>,
) -> (Session, tempfile::TempDir) {
    stage.seed(false);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Chat(ChatTab::Terminal));
    stage.shell.dirty = true;
    stage.shell.frame(stage.now);
    let mut size = None;
    while let Ok(event) = stage.events.try_recv() {
        if let UiEvent::Terminal(TerminalRequest::Open { cols, rows, .. }) = event {
            size = Some(Size::new(cols, rows));
        }
    }
    let size = size.expect("the tab asks for its shell");
    let dir = tempfile::tempdir().unwrap();
    let mut config = SessionConfig::new(dir.path().to_path_buf(), size);
    config.shell = Some("/bin/sh".to_string());
    config.env = vec![("PS1".into(), "$ ".into()), ("ENV".into(), String::new())];
    let session = Session::spawn(&config, events).unwrap();
    stage
        .shell
        .commands([UiCommand::Terminal(TerminalUpdate::Attach {
            agent_id: "a1".into(),
            session: session.clone(),
        })]);
    (session, dir)
}

/// What running output to the screen took.
#[derive(Default)]
pub(crate) struct Run {
    pub frames: Vec<Duration>,
    pub renders: Vec<Duration>,
    pub paints: Vec<Duration>,
    /// The whole frame rasterized on the CPU, as where there is no GPU
    pub rasters: Vec<Duration>,
    pub took: Duration,
}

impl Live {
    /// The window's loop, as output comes: each change is applied as the
    /// command the session sends and drawn, until the grid's text
    /// satisfies `done`.
    pub fn run_until(&mut self, done: impl Fn(&str) -> bool) -> Run {
        let started = Instant::now();
        let mut run = Run::default();
        loop {
            if self.stage.shell.dirty() {
                let t = Instant::now();
                self.stage.shell.frame(self.stage.now);
                run.frames.push(t.elapsed());
                let (render, paint) = self.stage.shell.stats.last;
                run.renders.push(render);
                run.paints.push(paint);
                if self.raster {
                    let scene = self.stage.shell.painter.scene();
                    let t = Instant::now();
                    text::with(|text| raster::paint(scene, text.atlas(), &mut self.pixels));
                    run.rasters.push(t.elapsed());
                }
                if done(&self.stage.shell.text()) {
                    run.took = started.elapsed();
                    return run;
                }
            }
            let left = PATIENCE.saturating_sub(started.elapsed());
            assert!(
                !left.is_zero(),
                "never got there:\n{}",
                self.stage.shell.text()
            );
            if self.changes.recv_timeout(left).is_ok() {
                self.stage
                    .shell
                    .commands([UiCommand::Terminal(TerminalUpdate::Changed)]);
            }
        }
    }

    /// Type `text` as keys, `\r` as Enter and `\x08` as Backspace.
    pub fn type_text(&mut self, text: &str) {
        use super::super::keys::Press;
        use winit::keyboard::NamedKey;
        for c in text.chars() {
            let mut buffer = [0; 4];
            let key = match c {
                '\r' => Press::of(NamedKey::Enter),
                '\x08' => Press::of(NamedKey::Backspace),
                c => Press::typing(c.encode_utf8(&mut buffer)),
            };
            self.stage.shell.key_pressed(&key, self.stage.now);
        }
    }
}

/// Whether a line of `text` shows `marker` printed, not typed after `echo`.
pub(crate) fn printed(text: &str, marker: &str) -> bool {
    let typed = format!("echo {marker}");
    text.lines()
        .any(|line| line.contains(marker) && !line.contains(&typed))
}

fn print_run(label: &str, run: &mut Run) {
    println!(
        "{label}: {:.1} ms to the screen, {} frames",
        run.took.as_secs_f64() * 1e3,
        run.frames.len()
    );
    report("  frame", &mut run.frames);
    report("  render", &mut run.renders);
    report("  paint", &mut run.paints);
    if !run.rasters.is_empty() {
        report("  rasterized on the CPU", &mut run.rasters);
    }
}

#[test]
#[ignore = "benchmark"]
fn terminal_timings() {
    for (width, height, scale) in [
        (1320.0, 860.0, 1.0),
        (2560.0, 1440.0, 1.0),
        (3840.0, 2160.0, 2.0),
    ] {
        time_window(Size2::new(width, height), scale);
    }
}

/// The timings of a window `size` pixels at `scale`.
fn time_window(size: Size2, scale: f32) {
    let mut live = open();
    live.stage.shell.resized(size, scale);
    live.stage.shell.frame(live.stage.now);
    live.raster = true;
    println!(
        "window {}x{} at {scale}: grid {}x{}, shell {:?}",
        size.width,
        size.height,
        live.stage.shell.cols,
        live.stage.shell.rows,
        live.session.size()
    );
    // A key and its echo on screen: the key, then its frame.
    let mut keys = Vec::new();
    for n in 1..=20 {
        let t = Instant::now();
        live.type_text("x");
        let want = format!("$ {}", "x".repeat(n));
        live.run_until(|text| text.contains(&want));
        keys.push(t.elapsed());
    }
    report("key to echo drawn (and rasterized)", &mut keys);
    live.type_text(&"\x08".repeat(20));
    live.run_until(|text| !text.contains("$ x"));

    let commands = [
        ("ls -la /usr/lib", "ls -la /usr/lib"),
        ("yes | head -n 200000", "yes | head -n 200000"),
        (
            "100000 numbered lines",
            "seq 1 100000 | sed 's/$/ lorem ipsum dolor sit amet/'",
        ),
    ];
    for (n, (label, command)) in commands.into_iter().enumerate() {
        let marker = format!("DONE{n}");
        let t = Instant::now();
        live.type_text(&format!("{command}; echo {marker}\r"));
        let mut run = live.run_until(|text| printed(text, &marker));
        run.took = t.elapsed();
        print_run(label, &mut run);
    }
}
