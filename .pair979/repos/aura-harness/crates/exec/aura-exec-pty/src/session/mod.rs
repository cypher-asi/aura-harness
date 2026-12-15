//! A shell on a pseudo-terminal, its output parsed by an [`Emulator`]:
//! the TERMINAL tab's session.
//!
//! # Threads
//!
//! Nothing here runs on the caller's thread for long. Three threads of
//! the session's own do the I/O:
//!
//! - the **reader** blocks on the PTY and passes each read on, bounded,
//!   so a program printing faster than it is parsed waits for it;
//! - the **parser** feeds what was read to the emulator, every chunk
//!   already waiting at once as one change (at most [`MAX_BATCH`] bytes),
//!   handing the screen to a frame waiting for it every few KiB so a
//!   flood never holds a frame up, writes the program's answers
//!   back, and tells [`SessionEvents::changed`] (or the host's
//!   [`Waker`]) once until the screen is drawn again ([`Session::render`]);
//! - the **writer** writes keys, pastes and answers to the PTY in order,
//!   so a program that doesn't read its input never blocks the UI.
//!
//! # Lifetime
//!
//! [`Session`] is a cheap handle; the session ends when the last handle
//! goes or [`Session::kill`] is called: the PTY closes and the shell
//! gets SIGHUP, as when a terminal window closes. When the shell exits on
//! its own, [`SessionEvents::exited`] says so and the screen stays as it
//! was left.

mod shell;
mod threads;

use crate::emulator::{Emulator, DEFAULT_SCROLLBACK};
use crate::error::PtyError;
use crate::palette::Palette;
use crate::snapshot::{Modes, Size, Snapshot};
use parking_lot::{Condvar, Mutex};
use portable_pty::{native_pty_system, ChildKiller, MasterPty, PtySize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

/// Most bytes parsed as one change of the screen.
pub const MAX_BATCH: usize = 256 * 1024;

/// What wakes the host the moment the screen changes after it was drawn,
/// called on the session's parser thread: a window's own wake-up, so a
/// change reaches the next frame without passing through anything else
/// ([`Session::set_waker`]). It must return at once.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// What the session tells its owner. Called on the session's threads.
pub trait SessionEvents: Send + Sync + 'static {
    /// The screen changed since it was last drawn. Called once until
    /// [`Session::render`] draws it again, unless the host that draws it
    /// set a [`Waker`], which is called instead.
    fn changed(&self);

    /// The shell reported it is in `dir` now (OSC 7).
    fn cwd_changed(&self, _dir: &Path) {}

    /// The shell exited, with its exit code when it had one.
    fn exited(&self, _code: Option<u32>) {}
}

/// How to start a session.
#[derive(Debug, Clone)]
pub struct SessionConfig {
    /// The shell's program; `None` is the user's (`$SHELL`)
    pub shell: Option<String>,
    /// The folder it starts in
    pub cwd: PathBuf,
    /// The terminal's size
    pub size: Size,
    /// Variables set for the shell besides the app's own
    pub env: Vec<(String, String)>,
    /// The app's variables the shell must not see
    pub env_remove: Vec<String>,
    /// Rows of history kept
    pub scrollback: usize,
    /// The colors programs are told the terminal has
    pub palette: Palette,
}

impl SessionConfig {
    /// The user's shell in `cwd`, `size`, with the defaults otherwise.
    #[must_use]
    pub fn new(cwd: PathBuf, size: Size) -> Self {
        Self {
            shell: None,
            cwd,
            size,
            env: Vec::new(),
            env_remove: Vec::new(),
            scrollback: DEFAULT_SCROLLBACK,
            palette: Palette::default(),
        }
    }
}

/// A running terminal: the shell, its PTY and its screen.
#[derive(Clone)]
pub struct Session {
    inner: Arc<Inner>,
}

pub(crate) struct Inner {
    pub(crate) emulator: Mutex<Emulator>,
    /// Bytes for the writer thread; `None` once the session is killed
    input: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    /// Whether the screen changed since it was last drawn
    pub(crate) dirty: AtomicBool,
    /// The host's own wake-up, called in place of [`SessionEvents::changed`]
    pub(crate) waker: Mutex<Option<Waker>>,
    /// Batches of output parsed so far, and the signal of a new one
    pub(crate) parsed: Mutex<u64>,
    pub(crate) parsed_signal: Condvar,
    /// The shell's exit: `Some(code)` once it exited
    pub(crate) exit: Mutex<Option<Option<u32>>>,
    pid: Option<u32>,
    program: String,
    /// The shell's rc files, removed with the session
    _integration: Option<tempfile::TempDir>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("program", &self.inner.program)
            .field("pid", &self.inner.pid)
            .finish_non_exhaustive()
    }
}

impl Session {
    /// Start `config`'s shell in a new terminal. Blocking (it spawns a
    /// process): call it off the async runtime.
    ///
    /// # Errors
    /// The folder doesn't exist, no PTY could be opened, or the shell or
    /// the session's threads could not start.
    pub fn spawn(config: &SessionConfig, events: Arc<dyn SessionEvents>) -> Result<Self, PtyError> {
        if !config.cwd.is_dir() {
            return Err(PtyError::NoFolder(config.cwd.clone()));
        }
        let size = config.size;
        let pair = native_pty_system()
            .openpty(pty_size(size))
            .map_err(|e| PtyError::Open(e.to_string()))?;
        let command = shell::shell_command(config);
        let program = command.program.clone();
        let spawn_error = |e: &dyn std::fmt::Display| PtyError::Spawn {
            shell: program.clone(),
            why: e.to_string(),
        };
        let child = pair
            .slave
            .spawn_command(command.builder)
            .map_err(|e| spawn_error(&e))?;
        // The shell holds the slave now; this end closing lets the PTY
        // hang up once the shell and its children are gone.
        drop(pair.slave);
        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| spawn_error(&e))?;
        let writer = pair.master.take_writer().map_err(|e| spawn_error(&e))?;
        let (input, input_rx) = mpsc::channel();
        let inner = Arc::new(Inner {
            emulator: Mutex::new(new_emulator(config)),
            input: Mutex::new(Some(input)),
            killer: Mutex::new(child.clone_killer()),
            master: Mutex::new(Some(pair.master)),
            dirty: AtomicBool::new(false),
            waker: Mutex::new(None),
            parsed: Mutex::new(0),
            parsed_signal: Condvar::new(),
            exit: Mutex::new(None),
            pid: child.process_id(),
            program: command.program,
            _integration: command.integration,
        });
        threads::start(
            &inner,
            threads::Ends {
                reader,
                writer,
                input_rx,
                child,
            },
            events,
        )?;
        Ok(Self { inner })
    }

    /// Send `bytes` to the shell as typed, and show the bottom of the
    /// screen again.
    ///
    /// # Errors
    /// [`PtyError::Exited`] once the shell is gone.
    pub fn write(&self, bytes: &[u8]) -> Result<(), PtyError> {
        self.inner.emulator.lock().scroll_to_bottom();
        self.send(bytes.to_vec())
    }

    fn send(&self, bytes: Vec<u8>) -> Result<(), PtyError> {
        if bytes.is_empty() {
            return Ok(());
        }
        let input = self.inner.input.lock();
        match input.as_ref() {
            Some(input) if self.exit_code().is_none() => {
                input.send(bytes).map_err(|_| PtyError::Exited)
            }
            _ => Err(PtyError::Exited),
        }
    }

    /// Paste `text`: line breaks become Enter, and when the program asked
    /// for bracketed paste it is wrapped so the program knows it was
    /// pasted, with any escape taken out so the paste can't end the
    /// bracket early.
    ///
    /// # Errors
    /// [`PtyError::Exited`] once the shell is gone.
    pub fn paste(&self, text: &str) -> Result<(), PtyError> {
        let bracketed = self.modes().bracketed_paste;
        self.write(&paste_bytes(text, bracketed))
    }

    /// Make the terminal `size`: the program is told (SIGWINCH) and the
    /// screen reflows. Nothing happens when it is that size already.
    pub fn resize(&self, size: Size) {
        {
            let mut emulator = self.inner.emulator.lock();
            if emulator.size() == size {
                return;
            }
            emulator.resize(size);
        }
        if let Some(master) = self.inner.master.lock().as_ref() {
            if let Err(e) = master.resize(pty_size(size)) {
                tracing::debug!(error = %e, "The terminal could not be resized");
            }
        }
        self.inner.dirty.store(true, Ordering::Release);
    }

    /// Wake the host that draws the screen with `waker` from now on, in
    /// place of [`SessionEvents::changed`]: a change after a frame drew
    /// the screen calls it at once on the parser thread, so it reaches
    /// the next frame without waiting behind whatever else the owner's
    /// events pass through, and the parser never waits on them. Called
    /// once now when a change is waiting to be drawn.
    pub fn set_waker(&self, waker: Waker) {
        if self.is_dirty() {
            waker();
        }
        *self.inner.waker.lock() = Some(waker);
    }

    /// Scroll the view `lines` up into the history (negative: down).
    pub fn scroll(&self, lines: i32) {
        self.inner.emulator.lock().scroll(lines);
    }

    /// Copy the visible screen into `into`, and note it drawn: the next
    /// change calls [`SessionEvents::changed`] again.
    pub fn render(&self, into: &mut Snapshot) {
        self.inner.dirty.store(false, Ordering::Release);
        let mut emulator = self.inner.emulator.lock();
        emulator.end_overdue_sync(Instant::now());
        emulator.snapshot_into(into);
    }

    /// How many batches of output were parsed so far, for
    /// [`Self::wait_for_output`].
    #[must_use]
    pub fn output_count(&self) -> u64 {
        *self.inner.parsed.lock()
    }

    /// Wait up to `timeout` for output parsed after [`Self::output_count`]
    /// said `seen`; returns whether some came. A key's echo comes back
    /// within a fraction of a millisecond, so waiting this long for it
    /// draws the key and its echo in the same frame.
    #[must_use]
    pub fn wait_for_output(&self, seen: u64, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut parsed = self.inner.parsed.lock();
        while *parsed == seen {
            if self
                .inner
                .parsed_signal
                .wait_until(&mut parsed, deadline)
                .timed_out()
            {
                return *parsed != seen;
            }
        }
        true
    }

    /// Whether the screen changed since it was last drawn.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.inner.dirty.load(Ordering::Acquire)
    }

    /// The modes the program set.
    #[must_use]
    pub fn modes(&self) -> Modes {
        self.inner.emulator.lock().modes()
    }

    /// The terminal's size.
    #[must_use]
    pub fn size(&self) -> Size {
        self.inner.emulator.lock().size()
    }

    /// The folder the shell last reported.
    #[must_use]
    pub fn cwd(&self) -> Option<PathBuf> {
        self.inner.emulator.lock().cwd().map(Path::to_path_buf)
    }

    /// The title the program set.
    #[must_use]
    pub fn title(&self) -> Option<String> {
        self.inner.emulator.lock().title()
    }

    /// Text the program copied (OSC 52), once.
    #[must_use]
    pub fn take_clipboard(&self) -> Option<String> {
        self.inner.emulator.lock().take_clipboard()
    }

    /// The colors programs that ask are told the terminal has.
    pub fn set_palette(&self, palette: Palette) {
        self.inner.emulator.lock().set_palette(palette);
    }

    /// The shell's exit code once it exited: `Some(None)` when it had
    /// none (killed by a signal it reports none for).
    #[must_use]
    pub fn exit_code(&self) -> Option<Option<u32>> {
        *self.inner.exit.lock()
    }

    /// Whether the shell is still running.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.exit_code().is_none()
    }

    /// The shell's process id.
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.inner.pid
    }

    /// End the session: the PTY closes and the shell is hung up on.
    pub fn kill(&self) {
        self.inner.kill();
    }

    /// Whether `self` and `other` are the same session.
    #[must_use]
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

impl Inner {
    fn kill(&self) {
        self.input.lock().take();
        self.master.lock().take();
        if self.exit.lock().is_none() {
            // Gone already when it exited on its own: nothing to do.
            let _ = self.killer.lock().kill();
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.kill();
    }
}

/// The screen of a session started with `config`.
fn new_emulator(config: &SessionConfig) -> Emulator {
    let mut emulator = Emulator::new(config.size, config.scrollback);
    emulator.set_palette(config.palette);
    emulator
}

fn pty_size(size: Size) -> PtySize {
    PtySize {
        rows: size.rows,
        cols: size.cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// What a paste of `text` writes: `\r` for each line break, wrapped in
/// `CSI 200~`..`CSI 201~` with escapes removed when `bracketed`.
#[must_use]
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    if !bracketed {
        return text.into_bytes();
    }
    let mut bytes = Vec::with_capacity(text.len() + 12);
    bytes.extend_from_slice(b"\x1b[200~");
    bytes.extend(text.bytes().filter(|&byte| byte != 0x1b));
    bytes.extend_from_slice(b"\x1b[201~");
    bytes
}
