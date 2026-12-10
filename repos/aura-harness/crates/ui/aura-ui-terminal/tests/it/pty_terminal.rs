//! The TERMINAL tab end to end through the App's public API: it asks for
//! the chat's shell, draws its screen, and keys reach it, so a real
//! shell, clear, vim and less work in it; a resize reaches the program,
//! Ctrl+` goes back to CHAT, and a shell that exited starts again.

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use aura_exec_pty::{Session, SessionConfig, SessionEvents, Size};
use aura_ui_terminal::events::{AgentSummary, TerminalRequest, TerminalUpdate, UiEvent};
use aura_ui_terminal::{render, App, ChatTab, PaneTab, Theme, UiCommand};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use std::path::Path;
use std::sync::{mpsc as std_mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const PATIENCE: Duration = Duration::from_secs(20);

struct Changed(Mutex<std_mpsc::Sender<()>>);

impl SessionEvents for Changed {
    fn changed(&self) {
        let _ = self.0.lock().unwrap().send(());
    }
}

/// An app showing agent `aa`'s TERMINAL tab, its shell `/bin/sh` in
/// `dir`, drawn on a `width` × `height` screen.
struct Tab {
    app: App,
    events: mpsc::Receiver<UiEvent>,
    changes: std_mpsc::Receiver<()>,
    screen: Terminal<TestBackend>,
    dir: tempfile::TempDir,
    /// The size of the shell the tab asked for last
    size: Size,
}

impl Tab {
    fn open(width: u16, height: u16) -> Self {
        let (tx, events) = mpsc::channel(64);
        let mut app = App::new().with_event_sender(tx);
        let agent = AgentSummary {
            id: "aa".to_string(),
            name: "AA".to_string(),
            ..AgentSummary::default()
        };
        app.process_command(UiCommand::SetAgents(vec![agent]));
        app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
        app.select_pane_tab(PaneTab::Chat(ChatTab::Terminal));
        let (_, changes) = std_mpsc::channel();
        let mut tab = Self {
            app,
            events,
            changes,
            screen: Terminal::new(TestBackend::new(width, height)).unwrap(),
            dir: tempfile::tempdir().unwrap(),
            size: Size::new(1, 1),
        };
        tab.attach();
        tab
    }

    /// Answer the app's request for the shell with one of the size it
    /// asked for, as the event loop does.
    fn attach(&mut self) {
        self.draw();
        let size = self.asked_size().expect("the tab asks for its shell");
        self.size = size;
        let (tx, changes) = std_mpsc::channel();
        let mut config = SessionConfig::new(self.dir.path().to_path_buf(), size);
        config.shell = Some("/bin/sh".to_string());
        // The same shell on every machine: no rc file, and nothing of the
        // user's settings, language or files in their home folder (vim's
        // and less's history, a `LESS` that changes how less pages).
        let home = self.dir.path().display().to_string();
        config.env = [
            ("PS1", "$ "),
            ("ENV", ""),
            ("HOME", home.as_str()),
            ("LC_ALL", "C"),
            ("LESS", ""),
        ]
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .to_vec();
        let session = Session::spawn(&config, Arc::new(Changed(Mutex::new(tx)))).unwrap();
        self.changes = changes;
        let update = TerminalUpdate::Attach {
            agent_id: "aa".to_string(),
            session,
        };
        self.app.process_command(UiCommand::Terminal(update));
        self.wait_for(|screen| screen.contains("$"));
    }

    /// The size of the shell the app asked for last, if it asked.
    fn asked_size(&mut self) -> Option<Size> {
        let mut asked = None;
        while let Ok(event) = self.events.try_recv() {
            if let UiEvent::Terminal(TerminalRequest::Open {
                agent_id,
                cols,
                rows,
            }) = event
            {
                assert_eq!(agent_id, "aa");
                asked = Some(Size::new(cols, rows));
            }
        }
        asked
    }

    fn draw(&mut self) -> String {
        let app = &mut self.app;
        self.screen
            .draw(|frame| render(frame, app, &Theme::default()))
            .unwrap();
        let buffer = self.screen.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Draw until the screen satisfies `ready`.
    fn wait_for(&mut self, ready: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let screen = self.draw();
            if ready(&screen) {
                return screen;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "the screen never got there:\n{screen}");
            let _ = self.changes.recv_timeout(left);
        }
    }

    fn key(&mut self, code: KeyCode, mods: KeyModifiers) {
        self.app.handle_key(KeyEvent::new(code, mods));
    }

    fn type_line(&mut self, line: &str) {
        for c in line.chars() {
            self.key(KeyCode::Char(c), KeyModifiers::NONE);
        }
        self.key(KeyCode::Enter, KeyModifiers::NONE);
    }
}

/// The rows of each panel of `screen`, trimmed.
fn panel_rows(screen: &str) -> impl Iterator<Item = &str> {
    screen
        .lines()
        .flat_map(|line| line.split('│'))
        .map(str::trim)
}

/// Whether a panel's row shows `text` alone.
fn row_shows(screen: &str, text: &str) -> bool {
    panel_rows(screen).any(|row| row == text)
}

fn installed(program: &str) -> bool {
    ["/usr/bin", "/bin", "/usr/local/bin"]
        .iter()
        .any(|dir| Path::new(dir).join(program).exists())
}

/// Whether `programs` are all installed; when not, says the test that
/// needs them is skipped.
fn needs(test: &str, programs: &[&str]) -> bool {
    let missing: Vec<&str> = programs.iter().copied().filter(|p| !installed(p)).collect();
    if !missing.is_empty() {
        eprintln!("skipping {test}: {} not installed", missing.join(", "));
    }
    missing.is_empty()
}

/// Whether a panel's row is one of vim's `~` rows past the file's end.
fn vim_tildes(screen: &str) -> bool {
    panel_rows(screen).any(|row| row == "~")
}

#[test]
fn the_terminal_tab_runs_a_real_shell_and_keys_reach_it() {
    let mut tab = Tab::open(100, 30);
    assert!(tab.app.terminal_takes_keys());
    tab.type_line("echo hi there");
    // Each line waits for the program that reads it, as a person would.
    // A shell that edits its line (bash, zsh; `/bin/sh` is bash on some
    // machines) turns the terminal's echo and line mode off while it
    // reads one, and turns them back on only once the line has ended:
    // keys typed in between reach the next program unechoed, so a
    // `started` typed right behind `cat` can show as `arted`, the `st`
    // read before the echo came back.
    tab.wait_for(|screen| row_shows(screen, "hi there") && row_shows(screen, "$"));

    // Ctrl-C interrupts the program instead of quitting the app. The
    // program is cat, waiting on its input once it has repeated a line:
    // a shell's `echo started; sleep 30` can take the Ctrl-C between its
    // echo and its sleep, and then sleeps on. The shell prints `cat-reads`
    // after it gave the terminal back, so the line typed then is echoed
    // and waits for cat.
    tab.type_line("echo cat-reads; cat");
    tab.wait_for(|screen| row_shows(screen, "cat-reads"));
    tab.type_line("started");
    tab.wait_for(|screen| panel_rows(screen).filter(|row| *row == "started").count() == 2);
    tab.key(KeyCode::Char('c'), KeyModifiers::CONTROL);
    // Wait for the prompt, as a person would, before typing again.
    tab.wait_for(|screen| row_shows(screen, "$"));
    tab.type_line("echo back");
    tab.wait_for(|screen| {
        screen
            .lines()
            .any(|l| l.contains("back") && !l.contains("echo"))
    });
}

#[test]
fn clear_empties_the_tab() {
    let mut tab = Tab::open(100, 30);
    tab.type_line("echo one-two-three");
    tab.wait_for(|screen| row_shows(screen, "one-two-three") && row_shows(screen, "$"));
    let clear = if installed("clear") {
        "clear"
    } else {
        "printf '\\033[H\\033[2J'"
    };
    tab.type_line(clear);
    tab.wait_for(|screen| !screen.contains("one-two-three"));
}

#[test]
fn vim_edits_a_file_in_the_tab() {
    if !needs("vim_edits_a_file_in_the_tab", &["vim"]) {
        return;
    }
    let mut tab = Tab::open(100, 30);
    // No vimrc and no viminfo: nothing of the machine's vim settings.
    tab.type_line("vim -u NONE -i NONE -N notes.txt");
    // Vim is up once its `~` rows are drawn. Its message line is no sign:
    // how it names the file (`"notes.txt" [New]`, or a full path cut to
    // `"<tes.txt" [New]` beside the ruler) changes from build to build.
    tab.wait_for(vim_tildes);
    // Each step waits for vim, as a person would: vim reads an Esc
    // followed at once by more keys as one key's code.
    tab.key(KeyCode::Char('i'), KeyModifiers::NONE);
    tab.wait_for(|screen| screen.contains("-- INSERT --"));
    for c in "hello from vim".chars() {
        tab.key(KeyCode::Char(c), KeyModifiers::NONE);
    }
    tab.key(KeyCode::Esc, KeyModifiers::NONE);
    tab.wait_for(|screen| !screen.contains("-- INSERT --"));
    tab.type_line(":wq");
    // Back at the prompt, with the main screen as it was.
    tab.wait_for(|screen| !vim_tildes(screen) && screen.contains("$ vim -u NONE"));
    let written = std::fs::read_to_string(tab.dir.path().join("notes.txt")).unwrap();
    assert_eq!(written, "hello from vim\n");
}

#[test]
fn less_pages_a_file_and_q_gives_the_prompt_back() {
    if !needs(
        "less_pages_a_file_and_q_gives_the_prompt_back",
        &["less", "seq"],
    ) {
        return;
    }
    let mut tab = Tab::open(100, 30);
    tab.type_line("seq 1000 1999 > numbers; less numbers");
    tab.wait_for(|screen| row_shows(screen, "1000") && !screen.contains("1999"));
    tab.key(KeyCode::Char(' '), KeyModifiers::NONE);
    tab.wait_for(|screen| !row_shows(screen, "1000"));
    tab.key(KeyCode::Char('q'), KeyModifiers::NONE);
    // Wait for the prompt before typing, as a person would. Keys that
    // reach the terminal before less has given its modes back are typed
    // ahead: those read while less still has echo and the Enter-to-newline
    // mapping off leave the shell waiting for a line's end, and those
    // echoed before the shell prints its prompt put the command's output
    // on the prompt's row.
    tab.wait_for(|screen| screen.contains("$ seq 1000 1999") && row_shows(screen, "$"));
    tab.type_line("echo after-less");
    tab.wait_for(|screen| row_shows(screen, "after-less"));
}

#[test]
fn a_resized_tab_resizes_the_shell() {
    let mut tab = Tab::open(100, 30);
    tab.screen = Terminal::new(TestBackend::new(140, 40)).unwrap();
    tab.draw();
    tab.type_line("stty size");
    let is_size = |row: &str| {
        row.split(' ').count() == 2 && row.chars().all(|c| c.is_ascii_digit() || c == ' ')
    };
    let screen = tab.wait_for(|screen| panel_rows(screen).any(is_size));
    let shown = panel_rows(&screen)
        .find(|row| is_size(row))
        .expect("stty's answer");
    let mut numbers = shown.split(' ').map(|n| n.parse::<u16>().unwrap());
    let (rows, cols) = (numbers.next().unwrap(), numbers.next().unwrap());
    assert!(
        cols > tab.size.cols && rows > tab.size.rows,
        "the shell grew from {:?}: {shown}",
        tab.size
    );
}

#[test]
fn ctrl_backtick_goes_back_to_chat() {
    let mut tab = Tab::open(100, 30);
    tab.key(KeyCode::Char('`'), KeyModifiers::CONTROL);
    assert_eq!(tab.app.chat_tab(), ChatTab::Chat);
    assert!(!tab.app.terminal_takes_keys());
}

#[test]
fn an_exited_shell_says_so_and_enter_starts_another() {
    let mut tab = Tab::open(100, 30);
    tab.type_line("exit");
    tab.wait_for(|screen| screen.contains("The shell exited"));
    tab.key(KeyCode::Enter, KeyModifiers::NONE);
    tab.attach();
    tab.type_line("echo again");
    tab.wait_for(|screen| row_shows(screen, "again"));
}
