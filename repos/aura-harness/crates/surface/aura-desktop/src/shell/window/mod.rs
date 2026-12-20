//! The shell in a window: the event loop, and what only a window can do.
//!
//! The loop sleeps until the window is told something, the session sends
//! commands, or the shell's next deadline comes. Whatever happened is
//! handed to the [`Shell`] at once; when that leaves it looking
//! different a frame is asked for, at most one per refresh of the
//! display. So a hundred commands and ten keys between two refreshes
//! cost one frame, and a window nothing happens in draws nothing.
//!
//! On the GPU a frame is shown from a thread of its own, since showing
//! it waits for the display; the next frame is drawn once that one was
//! shown. Waiting on the display never holds up input or commands.
//!
//! Commands come from the session's threads, which run below the window
//! in priority. A thread of the window's own takes them into an inbox,
//! and the loop is woken once for however many are waiting. It applies
//! them a few milliseconds' worth at a time, so a flood of them holds
//! neither input nor frames up.

mod ime;
mod inbox;
mod pacing;
mod picker;
mod stalls;

use super::keys::Press;
use super::screen::{Screen, Showing};
use super::signals::quit_on_signal;
use super::{Effect, Shell};
use super::{Handles, Options, WINDOW};
use crate::geom::{Point, Size};
use crate::scene::Scene;
use crate::text;
use anyhow::Context;
use aura_ui_terminal::PowerExit;
use inbox::{pump, Inbox, Intake};
use pacing::Pacer;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, DeviceId, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::SmolStr;
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{CursorIcon, UserAttentionType, Window, WindowId};

/// The window's title.
const TITLE: &str = "AURA";

/// The tallest the glyph atlas is let grow.
const ATLAS_LIMIT: u32 = 4096;

/// The display's refresh rate when it doesn't say, in millihertz.
const REFRESH: u32 = 60_000;

/// Why the loop was woken from outside the window.
pub enum Wake {
    /// The thread that shows frames showed one, or failed to.
    Presented(anyhow::Result<Showing>),
    /// Commands are waiting in the inbox.
    Commands,
    /// A TERMINAL tab's shell drew something new on its screen.
    Terminal,
    /// The session closed its end of the command channel.
    SessionEnded,
    /// Ctrl+C reached the process, or the system asked it to stop.
    Quit,
    /// The file picker a tab (by id) opened was closed, with the files
    /// picked, if any, or why it failed.
    FilesPicked {
        tab: u64,
        picked: Result<Vec<PathBuf>, String>,
    },
    /// The editor a tab (by id) opened on a file exited.
    EditorClosed {
        tab: u64,
        path: PathBuf,
        result: Result<(), String>,
    },
}

struct Handler {
    shell: Shell,
    pacer: Pacer,
    recorder: stalls::Recorder,
    proxy: EventLoopProxy<Wake>,
    window: Option<Arc<Window>>,
    screen: Option<Screen>,
    clipboard: Option<arboard::Clipboard>,
    /// The pointer's shape as the window was last told
    icon: CursorIcon,
    ime: ime::ImeState,
    failure: Option<anyhow::Error>,
}

/// Open the window on the session behind `handles` and run it until it
/// closes. Must run on the main thread, inside the async runtime.
///
/// # Errors
///
/// Fails when the window can't be opened or drawn into. Returns how a
/// power menu said the app ends, when one closed the window.
pub fn run(
    handles: Handles,
    options: &Options,
    launched: Instant,
) -> anyhow::Result<Option<PowerExit>> {
    let event_loop = EventLoop::<Wake>::with_user_event()
        .build()
        .context("starting the event loop")?;
    let runtime = tokio::runtime::Handle::try_current().context("no async runtime")?;
    let proxy = event_loop.create_proxy();
    let inbox = Arc::new(Inbox::default());
    let waker = proxy.clone();
    let commands = handles.commands;
    let shared = Arc::clone(&inbox);
    std::thread::Builder::new()
        .name("aura-intake".to_string())
        .spawn(move || {
            futures::executor::block_on(pump(commands, shared, move |wake| {
                waker.send_event(wake).is_ok()
            }));
        })
        .context("starting the thread that takes commands")?;
    let waker = proxy.clone();
    runtime.spawn(quit_on_signal(move |wake| waker.send_event(wake).is_ok()));
    // Long code is drawn plain while another thread, below the window in
    // priority, highlights it.
    let below = aura_app::priority::helper_thread_start();
    aura_ui_terminal::components::syntax::on_thread_start(below);
    aura_ui_terminal::components::syntax::highlight_later(true);
    let closing = Arc::clone(&inbox);
    let mut shell = Shell::new(handles.events, options, launched);
    let waker = proxy.clone();
    shell.set_terminal_waker(&terminal_waker(move |wake| waker.send_event(wake).is_ok()));
    let mut handler = Handler {
        shell,
        recorder: stalls::Recorder::start(),
        pacer: Pacer::new(Intake::new(inbox), pace(REFRESH)),
        proxy,
        window: None,
        screen: None,
        clipboard: None,
        icon: CursorIcon::Default,
        ime: ime::ImeState::default(),
        failure: None,
    };
    let ran = event_loop.run_app(&mut handler);
    closing.close();
    ran.context("running the event loop")?;
    let exit = handler.shell.power_exit();
    handler.failure.map_or(Ok(exit), Err)
}

/// What a shell calls on its own thread when its screen changed: it wakes
/// the loop with `wake` straight away, past the session's commands.
fn terminal_waker(wake: impl Fn(Wake) -> bool + Send + Sync + 'static) -> aura_exec_pty::Waker {
    Arc::new(move || {
        wake(Wake::Terminal);
    })
}

/// The least time between two frames on a display that refreshes
/// `millihertz` / 1000 times a second. A little under a refresh: where
/// the display holds frames back to its refresh this mustn't make one
/// miss it, and where nothing does (drawing on the CPU) it keeps the loop
/// from drawing frames faster than the display shows them.
fn pace(millihertz: u32) -> Duration {
    let millihertz = if millihertz >= 1000 {
        millihertz
    } else {
        REFRESH
    };
    Duration::from_micros(900_000_000 / u64::from(millihertz))
}

impl Handler {
    fn dispatch(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => self.fit(),
            WindowEvent::Focused(focused) => self.shell.focused(focused, Instant::now()),
            // Uncovered: what was drawn while it was hidden may never
            // have been shown.
            WindowEvent::Occluded(false) => {
                self.pacer.stale = true;
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            WindowEvent::ModifiersChanged(modifiers) => {
                self.shell.modifiers_changed(modifiers.state());
            }
            // Not the keys that were down when the window got the
            // keyboard, which the system makes up presses for.
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state.is_pressed() => {
                let press = Press {
                    plain: event.key_without_modifiers(),
                    text: event.text_with_all_modifiers().map(SmolStr::new),
                    key: event.logical_key,
                };
                self.shell.key_from_window(&press, Instant::now());
            }
            #[allow(clippy::cast_possible_truncation)]
            WindowEvent::CursorMoved { position, .. } => {
                self.shell
                    .pointer_moved(Point::new(position.x as f32, position.y as f32));
            }
            WindowEvent::CursorLeft { .. } => self.shell.pointer_left(),
            WindowEvent::MouseInput { state, button, .. } => {
                self.shell
                    .button(button, state.is_pressed(), Instant::now());
            }
            WindowEvent::DroppedFile(path) => self.shell.path_dropped(&path),
            WindowEvent::Ime(ime) => ime::heard(&mut self.shell, ime, Instant::now()),
            WindowEvent::MouseWheel { delta, .. } => self.shell.wheel(delta, Instant::now()),
            #[allow(clippy::cast_possible_truncation)]
            WindowEvent::PinchGesture { delta, .. } => self.shell.pinch(delta as f32),
            _ => {}
        }
    }

    // Keys heard raw: on X11 the Escape an input method takes, which
    // may end its composition without it saying so.

    fn open(&mut self, event_loop: &ActiveEventLoop) -> anyhow::Result<()> {
        let attributes = Window::default_attributes()
            .with_title(TITLE)
            .with_decorations(false)
            .with_inner_size(LogicalSize::new(WINDOW.width, WINDOW.height))
            .with_maximized(true);
        let window = event_loop
            .create_window(attributes)
            .context("opening the window")?;
        let window = Arc::new(window);
        let proxy = self.proxy.clone();
        let screen = Screen::new(&window, move |wake| proxy.send_event(wake).is_ok())?;
        let limit = screen
            .atlas_limit()
            .map_or(ATLAS_LIMIT, |most| most.min(ATLAS_LIMIT));
        text::with(|text| text.atlas_mut().set_limit(limit));
        self.window = Some(window);
        self.screen = Some(screen);
        self.fit();
        Ok(())
    }

    /// Take the window's size and the display's scale as they are now.
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    fn fit(&mut self) {
        let Some(window) = &self.window else {
            return;
        };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            // Minimized on some systems: nothing to draw into.
            return;
        }
        let refresh = window
            .current_monitor()
            .and_then(|monitor| monitor.refresh_rate_millihertz());
        self.pacer.pace = pace(refresh.unwrap_or(REFRESH));
        self.shell.resized(
            Size::new(size.width as f32, size.height as f32),
            window.scale_factor() as f32,
        );
        self.pacer.stale = true;
    }

    /// Draw a frame, and show it unless it is the one on screen.
    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(window), Some(screen)) = (&self.window, &mut self.screen) else {
            return;
        };
        let show = |scene: &Scene| {
            text::with(|text| screen.render(scene, text, || window.pre_present_notify()))
        };
        let result = self.pacer.frame(&mut self.shell, show);
        self.recorder.frame(
            self.shell.stats().last,
            matches!(screen, Screen::Gpu(_)),
            matches!(result, Some(Ok(Showing::Done(_) | Showing::Handed))),
        );
        if let Some(showing) = result {
            self.showing(showing, event_loop);
        }
    }

    /// Showing a frame went as `showing` says.
    fn showing(&mut self, showing: anyhow::Result<Showing>, event_loop: &ActiveEventLoop) {
        match showing {
            Ok(Showing::Done(took)) => {
                self.recorder.shown(took);
                self.pacer.stale = false;
                self.shell.stats().shown(Some(took));
            }
            Ok(Showing::Missed) => self.pacer.stale = true,
            Ok(Showing::Handed) => {}
            Err(error) => {
                self.failure = Some(error);
                event_loop.exit();
            }
        }
    }

    /// Do what the shell asked of its window.
    fn act(&mut self, event_loop: &ActiveEventLoop) {
        for effect in self.shell.take_effects() {
            match effect {
                Effect::Exit => event_loop.exit(),
                Effect::Attention => self.on_window(|window| {
                    window.request_user_attention(Some(UserAttentionType::Informational));
                }),
                Effect::Copy(text) => {
                    let chars = text.chars().count();
                    let result = self.copy(text);
                    self.shell.copied(chars, result);
                }
                Effect::Edit { tab, editor, path } => self.edit(tab, &editor, path),
                Effect::PickFiles { tab } => picker::open(tab, self.proxy.clone()),
                Effect::Drag => self.on_window(|window| {
                    let _ = window.drag_window();
                }),
                Effect::Resize(direction) => self.on_window(|window| {
                    let _ = window.drag_resize_window(direction);
                }),
                Effect::Minimize => self.on_window(|window| window.set_minimized(true)),
                Effect::ToggleMaximize => {
                    self.on_window(|window| window.set_maximized(!window.is_maximized()));
                }
            }
        }
    }

    fn on_window(&self, act: impl FnOnce(&Window)) {
        if let Some(window) = &self.window {
            act(window);
        }
    }

    fn copy(&mut self, text: String) -> Result<(), String> {
        if self.clipboard.is_none() {
            // Kept for as long as the window: on some systems the text is
            // only there while its owner is.
            self.clipboard = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
        }
        let clipboard = self.clipboard.as_mut().ok_or("no clipboard")?;
        clipboard.set_text(text).map_err(|e| e.to_string())
    }

    /// Run `editor` on `path` for a tab, and wake the loop when it exits.
    /// It is started from a thread of the window's, so it runs at the
    /// window's priority rather than the agents'.
    fn edit(&mut self, tab: u64, editor: &str, path: PathBuf) {
        let mut words = editor.split_whitespace().map(str::to_string);
        let program = words.next().unwrap_or_default();
        let arguments: Vec<String> = words.collect();
        let proxy = self.proxy.clone();
        let edited = path.clone();
        let started = std::thread::Builder::new()
            .name("aura-editor".to_string())
            .spawn(move || {
                let status = std::process::Command::new(program)
                    .args(arguments)
                    .arg(&edited)
                    .status();
                let result = match status {
                    Ok(status) if status.success() => Ok(()),
                    Ok(status) => Err(format!("editor exited with {status}")),
                    Err(e) => Err(e.to_string()),
                };
                let _ = proxy.send_event(Wake::EditorClosed {
                    tab,
                    path: edited,
                    result,
                });
            });
        if let Err(error) = started {
            self.shell.editor_closed(tab, path, Err(error.to_string()));
        }
    }
}

impl ApplicationHandler<Wake> for Handler {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        if let Err(error) = self.open(event_loop) {
            self.failure = Some(error);
            event_loop.exit();
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, wake: Wake) {
        match wake {
            Wake::Presented(showing) => {
                if let Some(screen) = &mut self.screen {
                    screen.presented();
                }
                match showing {
                    Ok(Showing::Done(took)) => {
                        self.recorder.shown(took);
                        self.pacer.stale = false;
                        self.shell.stats().shown_away(took);
                    }
                    other => self.showing(other, event_loop),
                }
            }
            // Applied once the loop has handled whatever else came.
            Wake::Commands => {}
            Wake::Terminal => self.shell.terminal_changed(),
            Wake::SessionEnded => self.shell.session_ended(),
            Wake::Quit => event_loop.exit(),
            Wake::FilesPicked { tab, picked } => match picked {
                Ok(paths) => self.shell.files_picked(tab, &paths),
                Err(why) => self.shell.picker_failed(tab, &why),
            },
            Wake::EditorClosed { tab, path, result } => {
                self.shell.editor_closed(tab, path, result);
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let input = self.pacer.heard(&event).then(Instant::now);
        if let WindowEvent::Occluded(hidden) = &event {
            self.recorder.visibility(*hidden);
        }
        self.dispatch(event_loop, event);
        if let Some(start) = input {
            self.recorder.dispatch(start, self.shell.dirty());
        }
    }

    fn new_events(&mut self, _: &ActiveEventLoop, _: winit::event::StartCause) {
        self.recorder.wake();
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device: DeviceId,
        event: DeviceEvent,
    ) {
        if let DeviceEvent::Key(key) = event {
            if key.state.is_pressed() {
                self.ime
                    .raw_key(&mut self.shell, key.physical_key, Instant::now());
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = self.pacer.catch_up(&mut self.shell);
        self.pacer.record_drain(&self.recorder);
        self.act(event_loop);
        // A frame still being shown says when it is, which wakes the loop
        // for the next.
        let ready = self.window.is_some() && self.screen.as_ref().is_some_and(Screen::ready);
        let (wake_at, frame) = self.pacer.next(&self.shell, now, ready);
        if let Some(window) = &self.window {
            let icon = self.shell.cursor_icon();
            if icon != self.icon {
                window.set_cursor(icon);
                self.icon = icon;
            }
            if frame {
                window.request_redraw();
            }
            self.ime.follow(window, &mut self.shell);
        }
        self.recorder.sleep(wake_at);
        event_loop.set_control_flow(ControlFlow::WaitUntil(wake_at));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        // While the display connection is still open: the GPU's EGL
        // display is torn down through it, and crashes once it is gone.
        self.screen = None;
        self.window = None;
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod terminal_tests;
