//! Real shells on a PTY: typing reaches them, their screen comes back,
//! resizes reach the program, Ctrl-C interrupts, and the folder and the
//! exit are reported.

#![cfg(unix)]

use aura_exec_pty::{Session, SessionConfig, SessionEvents, Size, Snapshot};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Longest a test waits for the shell.
const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Note {
    Changed,
    Cwd(PathBuf),
    Exited(Option<u32>),
}

pub(crate) struct Recorder(Mutex<mpsc::Sender<Note>>);

impl SessionEvents for Recorder {
    fn changed(&self) {
        let _ = self.0.lock().expect("lock").send(Note::Changed);
    }
    fn cwd_changed(&self, dir: &Path) {
        let _ = self
            .0
            .lock()
            .expect("lock")
            .send(Note::Cwd(dir.to_path_buf()));
    }
    fn exited(&self, code: Option<u32>) {
        let _ = self.0.lock().expect("lock").send(Note::Exited(code));
    }
}

/// A shell running in `dir`, and what it reports.
pub(crate) fn start(shell: &str, dir: &Path, size: Size) -> (Session, mpsc::Receiver<Note>) {
    let (tx, rx) = mpsc::channel();
    let mut config = SessionConfig::new(dir.to_path_buf(), size);
    config.shell = Some(shell.to_string());
    config.env = vec![("PS1".into(), "$ ".into()), ("ENV".into(), String::new())];
    let session = Session::spawn(&config, Arc::new(Recorder(Mutex::new(tx)))).expect("spawned");
    (session, rx)
}

/// Draw `session` until `ready` holds for its screen.
pub(crate) fn wait_for(
    session: &Session,
    notes: &mpsc::Receiver<Note>,
    ready: impl Fn(&Snapshot) -> bool,
) -> Snapshot {
    let deadline = Instant::now() + PATIENCE;
    let mut shot = Snapshot::default();
    loop {
        session.render(&mut shot);
        if ready(&shot) {
            return shot;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(
            !left.is_zero(),
            "the screen never got there:\n{}",
            shot.text()
        );
        let _ = notes.recv_timeout(left);
    }
}

fn prompt_shown(shot: &Snapshot) -> bool {
    shot.text().ends_with('$')
}

#[test]
fn typed_lines_run_and_their_output_shows() {
    let dir = tempfile::tempdir().expect("dir");
    let (session, notes) = start("/bin/sh", dir.path(), Size::new(40, 10));
    wait_for(&session, &notes, prompt_shown);
    session.write(b"echo hi there\r").expect("typed");
    wait_for(&session, &notes, |shot| shot.text().contains("\nhi there"));
}

#[test]
fn clear_empties_the_screen() {
    let dir = tempfile::tempdir().expect("dir");
    let (session, notes) = start("/bin/sh", dir.path(), Size::new(40, 10));
    wait_for(&session, &notes, prompt_shown);
    session
        .write(b"echo one; echo two; printf '\\033[H\\033[2J'\r")
        .expect("typed");
    let shot = wait_for(&session, &notes, |shot| {
        !shot.text().contains("two") && prompt_shown(shot)
    });
    assert_eq!(shot.text(), "$");
}

#[test]
fn a_resize_reaches_the_program() {
    let dir = tempfile::tempdir().expect("dir");
    let (session, notes) = start("/bin/sh", dir.path(), Size::new(40, 10));
    wait_for(&session, &notes, prompt_shown);
    session.resize(Size::new(73, 21));
    session.write(b"stty size\r").expect("typed");
    wait_for(&session, &notes, |shot| shot.text().contains("21 73"));
}

#[test]
fn a_full_screen_program_takes_the_alternate_screen_and_reads_keys() {
    let dir = tempfile::tempdir().expect("dir");
    let (session, notes) = start("/bin/sh", dir.path(), Size::new(40, 10));
    wait_for(&session, &notes, prompt_shown);
    session
        .write(b"printf '\\033[?1049hED%sOR' IT; read k; printf '\\033[?1049l'; echo got $k\r")
        .expect("typed");
    wait_for(&session, &notes, |shot| {
        shot.modes.alt_screen && shot.text().contains("EDITOR")
    });
    session.write(b"q\r").expect("typed");
    let shot = wait_for(&session, &notes, |shot| shot.text().contains("got q"));
    assert!(!shot.modes.alt_screen);
    assert!(!shot.text().contains("EDITOR"));
}

#[test]
fn ctrl_c_interrupts_the_running_program() {
    let dir = tempfile::tempdir().expect("dir");
    let (session, notes) = start("/bin/sh", dir.path(), Size::new(40, 10));
    wait_for(&session, &notes, prompt_shown);
    // Ctrl-C drops a line the shell hasn't read yet, and goes to the
    // shell itself until the job is in the foreground: wait until the
    // job says it started. Its child process prints that once the shell
    // made its group the terminal's foreground one.
    session
        .write(b"sh -c 'echo started; exec sleep 30'\r")
        .expect("typed");
    wait_for(&session, &notes, |shot| shot.text().contains("\nstarted"));
    session.write(b"\x03").expect("typed");
    session.write(b"echo after\r").expect("typed");
    // Well before the sleep would have ended. The echo's output may follow
    // the prompt drawn after the interrupt.
    wait_for(&session, &notes, |shot| {
        shot.text()
            .lines()
            .any(|line| line.ends_with("after") && !line.contains("echo"))
    });
}

#[test]
fn the_shells_exit_is_reported() {
    let dir = tempfile::tempdir().expect("dir");
    let (session, notes) = start("/bin/sh", dir.path(), Size::new(40, 10));
    wait_for(&session, &notes, prompt_shown);
    session.write(b"exit 3\r").expect("typed");
    let deadline = Instant::now() + PATIENCE;
    while session.is_running() {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "the shell never exited");
        if notes.recv_timeout(left) == Ok(Note::Exited(Some(3))) {
            break;
        }
    }
    assert_eq!(session.exit_code(), Some(Some(3)));
    assert!(session.write(b"x").is_err(), "nothing to type into");
}

#[test]
fn bash_reports_the_folder_it_moves_to() {
    if !Path::new("/bin/bash").exists() {
        return;
    }
    let dir = tempfile::tempdir().expect("dir");
    let sub = dir.path().join("sub");
    std::fs::create_dir(&sub).expect("sub");
    let (session, notes) = start("/bin/bash", dir.path(), Size::new(60, 10));
    session.write(b"cd sub\r").expect("typed");
    let deadline = Instant::now() + PATIENCE;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "no folder was reported");
        match notes.recv_timeout(left) {
            Ok(Note::Cwd(cwd)) if cwd.ends_with("sub") => break,
            Ok(Note::Changed) => session.render(&mut Snapshot::default()),
            _ => {}
        }
    }
    let cwd = session.cwd().expect("a folder");
    assert_eq!(cwd.canonicalize().ok(), sub.canonicalize().ok());
}

#[test]
fn a_missing_folder_is_refused() {
    let dir = tempfile::tempdir().expect("dir");
    let config = SessionConfig::new(dir.path().join("gone"), Size::new(10, 5));
    let (tx, _rx) = mpsc::channel();
    let spawned = Session::spawn(&config, Arc::new(Recorder(Mutex::new(tx))));
    assert!(spawned.is_err());
}
