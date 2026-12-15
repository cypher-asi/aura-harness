//! Terminal abstraction for the UI.
//!
//! Provides a high-level interface for terminal operations using ratatui and crossterm.

mod appearance;
pub mod frames;
mod keyboard;

use crate::{alerts, clipboard, graphics, layout::LayoutMode, renderer, App, Theme};
use crossterm::{
    cursor::{SetCursorStyle, Show},
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableMouseCapture, Event, KeyCode,
        KeyEventKind, KeyModifiers, PopKeyboardEnhancementFlags,
    },
    execute, queue,
    terminal::{
        disable_raw_mode, enable_raw_mode, BeginSynchronizedUpdate, EndSynchronizedUpdate,
        EnterAlternateScreen, LeaveAlternateScreen,
    },
};
use keyboard::{
    enable_bracketed_paste, enable_keyboard_enhancement, keyboard_enhancement_supported,
    legacy_control_key,
};
use ratatui::{backend::CrosstermBackend, Frame, Terminal as RatatuiTerminal};
use std::io::{self, Stdout, Write};
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use tracing::{error, warn};

/// Terminal wrapper providing high-level UI operations.
pub struct Terminal {
    inner: RatatuiTerminal<CrosstermBackend<Stdout>>,
    theme: Theme,
    /// What `theme` follows: the user's day or night and borders
    looks: appearance::Looks,
    width: u16,
    height: u16,
    /// Whether mouse capture is currently enabled
    mouse_capture_enabled: bool,
    /// Kitty graphics protocol state; a no-op when the terminal doesn't
    /// support it.
    graphics: graphics::GraphicsState,
    /// Whether the terminal speaks the kitty keyboard protocol, so
    /// [`enable_keyboard_enhancement`] can be pushed again after the
    /// editor hands the screen back.
    keyboard_supported: bool,
    /// Whether our keyboard enhancement flags are on the terminal's stack
    /// for the alternate screen, and so must be popped before leaving it.
    keyboard_enhanced: bool,
}

impl Terminal {
    /// Create a new terminal with the given theme.
    ///
    /// # Errors
    ///
    /// Returns error if terminal initialization fails.
    pub fn new(theme: Theme) -> io::Result<Self> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(
            stdout,
            EnterAlternateScreen,
            EnableMouseCapture,
            Show,
            SetCursorStyle::BlinkingBar
        )?;
        enable_bracketed_paste(&mut stdout);
        let keyboard_supported = keyboard_enhancement_supported();
        let keyboard_enhanced = keyboard_supported && enable_keyboard_enhancement(&mut stdout);
        let backend = CrosstermBackend::new(stdout);
        let mut inner = RatatuiTerminal::new(backend)?;
        inner.clear()?;
        let size = inner.size()?;
        let protocol = graphics::detect(|name| std::env::var(name).ok());

        Ok(Self {
            inner,
            looks: appearance::Looks::of(&theme),
            theme,
            width: size.width,
            height: size.height,
            mouse_capture_enabled: true,
            graphics: graphics::GraphicsState::new(protocol),
            keyboard_supported,
            keyboard_enhanced,
        })
    }

    /// Get the current layout mode based on terminal width.
    #[must_use]
    pub const fn layout_mode(&self) -> LayoutMode {
        LayoutMode::from_width(self.width)
    }

    /// Get the current theme.
    #[must_use]
    pub const fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Set a new theme.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    /// Get the terminal width.
    #[must_use]
    pub const fn width(&self) -> u16 {
        self.width
    }

    /// Get the terminal height.
    #[must_use]
    pub const fn height(&self) -> u16 {
        self.height
    }

    /// Update terminal size from actual dimensions.
    fn update_size(&mut self) -> io::Result<()> {
        let size = self.inner.size()?;
        self.width = size.width;
        self.height = size.height;
        Ok(())
    }

    /// Run the main event loop.
    ///
    /// # Errors
    ///
    /// Returns error if rendering or event handling fails.
    pub fn run(&mut self, app: &mut App) -> Result<(), crate::TerminalError> {
        Ok(frames::run(self, app)?)
    }

    /// Draw `app` as it is, as one update of the screen.
    fn draw_app(&mut self, app: &mut App) -> io::Result<()> {
        // Drawing moves the terminal's cursor from cell to cell; shown
        // half drawn, the input's cursor would jump about and blink anew
        // with every frame while anything on screen streams.
        queue!(self.inner.backend_mut(), BeginSynchronizedUpdate)?;
        let drawn = self.draw_cells(app);
        let ended = execute!(self.inner.backend_mut(), EndSynchronizedUpdate);
        drawn.and(ended)
    }

    /// Draw `app`'s cells, copy what it asked to, and lay its images over
    /// the cells.
    fn draw_cells(&mut self, app: &mut App) -> io::Result<()> {
        self.follow_appearance(app);
        let theme = self.theme.clone();
        let frame = self.inner.draw(|frame| {
            renderer::render(frame, app, &theme);
            // Here and not in `render`: the desktop finds empty bars by
            // their unpainted cells.
            if theme.fills_background() {
                appearance::fill_background(frame.buffer_mut(), &theme);
            }
        })?;
        if let Some(text) = app.take_copy_text(frame.buffer) {
            let result = clipboard::copy(self.inner.backend_mut(), &text);
            app.notify_copied(text.chars().count(), &result);
        }
        // Overlay Kitty graphics-protocol images over the cells ratatui
        // just painted, if the terminal supports it.  The half-block
        // rendering already in the buffer acts as an automatic fallback
        // for terminals that silently ignore APC sequences.
        if self.graphics.protocol().is_kitty() {
            let placements = app.visible_image_placements();
            let wanted: Vec<graphics::Placement<'_>> = placements
                .iter()
                .filter_map(|(slot, rect, preview)| {
                    preview.graphics_png().map(|png| graphics::Placement {
                        image_id: preview.id(),
                        slot: *slot,
                        rect: *rect,
                        png,
                    })
                })
                .collect();
            if let Err(e) = self.graphics.sync(self.inner.backend_mut(), &wanted) {
                warn!(error = %e, "Kitty graphics sync failed");
            }
        }
        Ok(())
    }

    /// Ring the bell once for everything `app` wants the user to notice,
    /// and show each as a desktop notification when those are on.
    fn raise_alerts(&mut self, app: &mut App) {
        let alerts = app.take_alerts();
        if alerts.is_empty() {
            return;
        }
        let settings = *app.alert_settings();
        if settings.bell {
            let backend = self.inner.backend_mut();
            if let Err(e) = backend.write_all(b"\x07").and_then(|()| backend.flush()) {
                warn!(error = %e, "Failed to ring the terminal bell");
            }
        }
        if settings.desktop {
            for alert in &alerts {
                alerts::desktop_notify(alert);
            }
        }
    }

    /// Apply one terminal event to `app`. Returns `true` to quit.
    fn handle_event(&mut self, app: &mut App, event: &Event) -> bool {
        match *event {
            Event::Key(key) => self.handle_key_event(app, key),
            Event::Resize(width, height) => {
                self.width = width;
                self.height = height;
                app.clear_selection();
                false
            }
            Event::Mouse(mouse) => {
                // When Shift is held, disable mouse capture to allow terminal's
                // native text selection (Shift+click+drag to select, auto-copies
                // to clipboard in most terminal emulators like Windows Terminal)
                if mouse.modifiers.contains(KeyModifiers::SHIFT) {
                    if self.mouse_capture_enabled {
                        let _ = execute!(self.inner.backend_mut(), DisableMouseCapture);
                        self.mouse_capture_enabled = false;
                    }
                    return false;
                }

                // Re-enable mouse capture if it was disabled for selection
                self.enable_mouse_capture();
                app.handle_mouse(mouse);
                false
            }
            Event::Paste(ref text) => {
                app.handle_paste(text);
                false
            }
            _ => false,
        }
    }

    /// Apply one key to `app`. Returns `true` to quit.
    fn handle_key_event(&mut self, app: &mut App, key: crossterm::event::KeyEvent) -> bool {
        // Re-enable mouse capture if it was disabled for text selection
        self.enable_mouse_capture();

        // Only process key press events (not release or repeat)
        // This fixes double-character input on Windows
        if key.kind != KeyEventKind::Press {
            return false;
        }
        let key = legacy_control_key(key);
        // The TERMINAL tab's shell takes Ctrl+C and Ctrl+D too.
        if app.terminal_takes_keys() {
            return app.handle_key(key).should_quit();
        }

        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            // Ctrl+C: copy the mouse selection, else cancel or quit
            if app.request_copy() {
                return false;
            }
            if !app.is_busy() {
                return true;
            }
            app.cancel();
            false
        } else if key.code == KeyCode::Char('d') && key.modifiers.contains(KeyModifiers::CONTROL) {
            // Ctrl+D: quit
            true
        } else {
            app.handle_key(key).should_quit()
        }
    }

    /// Hand the screen to the user's editor (`$VISUAL`, then `$EDITOR`,
    /// then `vi`) on `path` and take it back once the editor exits.
    fn edit_file(&mut self, path: &Path) -> io::Result<()> {
        // The flags would make the editor's keys arrive as CSI u codes it
        // may not read; they belong to the alternate screen we leave.
        self.disable_keyboard_enhancement();
        disable_raw_mode()?;
        let _ = execute!(self.inner.backend_mut(), DisableBracketedPaste);
        execute!(
            self.inner.backend_mut(),
            DisableMouseCapture,
            LeaveAlternateScreen
        )?;
        // No timeout: the editor is interactive and runs until the user quits it.
        let status = editor_command(path).status();
        enable_raw_mode()?;
        execute!(
            self.inner.backend_mut(),
            EnterAlternateScreen,
            EnableMouseCapture
        )?;
        enable_bracketed_paste(self.inner.backend_mut());
        self.keyboard_enhanced =
            self.keyboard_supported && enable_keyboard_enhancement(self.inner.backend_mut());
        self.mouse_capture_enabled = true;
        self.inner.clear()?;
        match status? {
            status if status.success() => Ok(()),
            status => Err(io::Error::other(format!("editor exited with {status}"))),
        }
    }

    /// Pop the keyboard enhancement flags pushed by [`Self::new`], if they
    /// are on. A failure is only logged: the worst outcome is a terminal
    /// that keeps reporting keys as CSI u codes.
    fn disable_keyboard_enhancement(&mut self) {
        if !std::mem::take(&mut self.keyboard_enhanced) {
            return;
        }
        if let Err(e) = execute!(self.inner.backend_mut(), PopKeyboardEnhancementFlags) {
            tracing::debug!(error = %e, "Failed to pop keyboard enhancement flags");
        }
    }

    fn enable_mouse_capture(&mut self) {
        if !self.mouse_capture_enabled {
            let _ = execute!(self.inner.backend_mut(), EnableMouseCapture);
            self.mouse_capture_enabled = true;
        }
    }

    /// Render a single frame (for testing or custom loops).
    ///
    /// # Errors
    ///
    /// Returns error if rendering fails.
    pub fn render<F>(&mut self, f: F) -> io::Result<()>
    where
        F: FnOnce(&mut Frame, &Theme),
    {
        let theme = self.theme.clone();
        self.inner.draw(|frame| f(frame, &theme))?;
        Ok(())
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        // Always restore terminal state on exit. The keyboard flags go
        // first: each screen keeps its own stack of them.
        self.disable_keyboard_enhancement();
        if let Err(e) = disable_raw_mode() {
            error!(error = %e, "Failed to disable raw mode");
        }
        let _ = execute!(self.inner.backend_mut(), DisableBracketedPaste);
        if let Err(e) = execute!(
            self.inner.backend_mut(),
            DisableMouseCapture,
            LeaveAlternateScreen
        ) {
            error!(error = %e, "Failed to leave alternate screen");
        }
    }
}

impl frames::Screen for Terminal {
    fn before_frame(&mut self, app: &mut App) -> io::Result<bool> {
        self.raise_alerts(app);
        if let Some(path) = app.take_editor_request() {
            let result = self.edit_file(&path);
            app.editor_closed(path, &result);
            return Ok(true);
        }
        if app.take_paste_request() {
            app.paste_clipboard(clipboard::read());
        }
        // A middle click: mouse capture keeps it from the host terminal.
        if app.take_primary_paste_request() {
            app.paste_primary(clipboard::read_selection(clipboard::Selection::Primary));
        }
        // A terminal has no file picker: the input asks for a path.
        if app.take_attach_request() {
            app.ask_attach_path();
        }
        Ok(false)
    }

    fn resized(&mut self) -> io::Result<bool> {
        let size = (self.width, self.height);
        self.update_size()?;
        Ok(size != (self.width, self.height))
    }

    fn draw(&mut self, app: &mut App) -> io::Result<()> {
        self.draw_app(app)
    }

    fn poll(&mut self, timeout: Duration) -> io::Result<bool> {
        event::poll(timeout)
    }

    fn handle_input(&mut self, app: &mut App) -> io::Result<bool> {
        let event = event::read()?;
        Ok(self.handle_event(app, &event))
    }
}

/// Command that opens `path` in the user's editor. The editor variable may
/// carry arguments, e.g. `code --wait`.
fn editor_command(path: &Path) -> Command {
    let editor = ["VISUAL", "EDITOR"]
        .iter()
        .filter_map(|var| std::env::var(var).ok())
        .find(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "vi".to_string());
    let mut parts = editor.split_whitespace();
    let mut command = Command::new(parts.next().unwrap_or("vi"));
    command.args(parts).arg(path);
    command
}

/// Result of handling a key event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyResult {
    /// Whether the app should quit
    quit: bool,
}

impl KeyResult {
    /// Create a result indicating continue.
    #[must_use]
    pub const fn continue_running() -> Self {
        Self { quit: false }
    }

    /// Create a result indicating quit.
    #[must_use]
    pub const fn quit() -> Self {
        Self { quit: true }
    }

    /// Check if this result indicates quitting.
    #[must_use]
    pub const fn should_quit(self) -> bool {
        self.quit
    }
}

#[cfg(test)]
mod tests;
