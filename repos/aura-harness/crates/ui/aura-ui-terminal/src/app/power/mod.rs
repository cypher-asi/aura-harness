//! The power menu: Shut down, Restart and Force quit, and the dialogs
//! that follow them, standing over everything else on screen.
//!
//! The desktop opens the menu from the power box right of its close box
//! ([`App::open_power_menu`]); the terminal from `/shutdown`, `/restart`
//! and `/forcequit`, as it has no window controls of its own.
//!
//! Shut down and Restart send [`UiEvent::PowerStop`] and show the stop
//! as the session reports it ([`UiCommand::PowerProgress`]): turns still
//! ending, the build check, and the end. A stop that ended with the
//! build passing, or with no build to check, leaves the app's
//! [`App::power_exit`] set, and its host quits or restarts. A failed
//! check shows its errors and asks: quit anyway, or cancel. The work is
//! stopped by then, so cancel reopens aura on the build it runs now,
//! which a failed build left as it was, and the work resumes there.
//!
//! Force quit asks first, then sets [`PowerExit::Force`]: the host
//! leaves at once, without stopping anything.

use super::{contains, App};
use crate::components::menu::{self, row_at};
use crate::components::MenuStep;
use crate::events::{BuildCheck, PowerProgress, PowerStop, StopStage, UiEvent};
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

#[cfg(test)]
mod tests;

/// How the app is to end, once a power menu choice says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerExit {
    /// Quit as the close box does
    Quit,
    /// Quit, then start the app again from its executable
    Relaunch,
    /// Leave at once, stopping nothing
    Force,
}

/// An entry of the power menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PowerItem {
    Shutdown,
    Restart,
    ForceQuit,
}

impl PowerItem {
    /// The menu's entries, top to bottom.
    pub(crate) const ALL: [Self; 3] = [Self::Shutdown, Self::Restart, Self::ForceQuit];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Shutdown => "Shut down",
            Self::Restart => "Restart",
            Self::ForceQuit => "Force quit…",
        }
    }
}

/// What the power menu shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PowerStage {
    /// The menu, with its highlighted entry
    Menu { selected: usize },
    /// Force quit asks first; No goes back to `back`
    ConfirmForceQuit { back: Option<Box<PowerStage>> },
    /// A stop under way, at `stage` (never `Stopped`)
    Stopping { stop: PowerStop, stage: StopStage },
    /// The stop ended and the build check failed
    CheckFailed {
        stop: PowerStop,
        command: String,
        errors: Vec<String>,
    },
}

/// The power menu's state.
#[derive(Debug, Clone, Default)]
pub(crate) struct PowerMenu {
    /// What it shows; `None` while it is closed
    pub(crate) stage: Option<PowerStage>,
    /// How the app is to end, once it is decided
    exit: Option<PowerExit>,
    /// Where the menu was drawn in the last frame
    pub(crate) area: Option<Rect>,
}

impl App {
    /// Open the power menu, unless a stop is already under way.
    pub fn open_power_menu(&mut self) {
        if self.power.stage.is_none() {
            self.release_pointer();
            self.power.stage = Some(PowerStage::Menu { selected: 0 });
            self.request_redraw();
        }
    }

    /// How the app is to end, once the power menu decided it: the host
    /// then quits, restarts or leaves at once.
    #[must_use]
    pub const fn power_exit(&self) -> Option<PowerExit> {
        self.power.exit
    }

    /// What the power menu shows, while it is open.
    pub(crate) const fn power_stage(&self) -> Option<&PowerStage> {
        self.power.stage.as_ref()
    }

    /// Record where the power menu was drawn this frame.
    pub(crate) const fn set_power_area(&mut self, area: Option<Rect>) {
        self.power.area = area;
    }

    /// Where the power menu was drawn last frame, while it is open.
    pub(crate) fn power_menu_area(&self) -> Option<Rect> {
        matches!(self.power.stage, Some(PowerStage::Menu { .. }))
            .then_some(self.power.area)
            .flatten()
    }

    /// Start a Shut down or Restart: ask the session to stop, and show
    /// it stopping. Without a session there is nothing to stop.
    pub(crate) fn start_power_stop(&mut self, stop: PowerStop) {
        self.power.stage = Some(PowerStage::Stopping {
            stop,
            stage: StopStage::Stopping { running: 0 },
        });
        if !self.try_send_event(UiEvent::PowerStop(stop)) {
            self.power_stopped(stop, BuildCheck::Skipped);
        }
        self.request_redraw();
    }

    /// Ask before force quitting; No goes back to what was shown.
    pub(crate) fn ask_force_quit(&mut self) {
        let back = self.power.stage.take().map(Box::new);
        self.power.stage = Some(PowerStage::ConfirmForceQuit { back });
        self.request_redraw();
    }

    /// The session reported how a power stop goes. A tab that did not
    /// start it shows it all the same: every tab of the window ends.
    pub(crate) fn power_progress(&mut self, progress: PowerProgress) {
        let PowerProgress { stop, stage } = progress;
        match stage {
            StopStage::Stopped { check, .. } => self.power_stopped(stop, check),
            stage => {
                // A force quit being confirmed stays on top.
                if let Some(PowerStage::ConfirmForceQuit { back }) = &mut self.power.stage {
                    *back = Some(Box::new(PowerStage::Stopping { stop, stage }));
                } else {
                    self.release_pointer();
                    self.power.stage = Some(PowerStage::Stopping { stop, stage });
                }
            }
        }
        self.request_redraw();
    }

    /// The session ended while a power stop was under way, as one that
    /// has no stop of its own ends (the desktop's demo): stopped, with no
    /// build to check.
    pub fn session_gone(&mut self) {
        if let Some(PowerStage::Stopping { stop, .. }) = self.power.stage {
            self.power_stopped(stop, BuildCheck::Skipped);
        }
    }

    /// The stop for `stop` is over and its build check went as `check`.
    fn power_stopped(&mut self, stop: PowerStop, check: BuildCheck) {
        match check {
            BuildCheck::Failed { command, errors } => {
                self.power.stage = Some(PowerStage::CheckFailed {
                    stop,
                    command,
                    errors,
                });
            }
            BuildCheck::Skipped | BuildCheck::Passed => {
                self.power.exit.get_or_insert(match stop {
                    PowerStop::Shutdown => PowerExit::Quit,
                    PowerStop::Restart => PowerExit::Relaunch,
                });
            }
        }
    }

    /// A key while the power menu is on top, which takes every key.
    pub(super) fn power_key(&mut self, key: KeyEvent) {
        let Some(stage) = self.power.stage.clone() else {
            return;
        };
        match stage {
            PowerStage::Menu { selected } => self.power_menu_key(selected, key.code),
            PowerStage::ConfirmForceQuit { back } => match key.code {
                KeyCode::Char('y' | 'Y') | KeyCode::Enter => {
                    self.power.exit = Some(PowerExit::Force);
                }
                KeyCode::Char('n' | 'N') | KeyCode::Esc => self.power.stage = back.map(|b| *b),
                _ => {}
            },
            PowerStage::Stopping { .. } => {
                if matches!(key.code, KeyCode::Char('f' | 'F')) {
                    self.ask_force_quit();
                }
            }
            PowerStage::CheckFailed { .. } => match key.code {
                KeyCode::Char('q' | 'Q') => self.power.exit = Some(PowerExit::Quit),
                KeyCode::Char('c' | 'C') | KeyCode::Esc => {
                    self.power.exit = Some(PowerExit::Relaunch);
                }
                _ => {}
            },
        }
        self.request_redraw();
    }

    /// A key on the menu: the arrows, Home and End move the highlight,
    /// Enter picks, anything else closes it.
    fn power_menu_key(&mut self, selected: usize, code: KeyCode) {
        let step = match code {
            KeyCode::Up => Some(MenuStep::Up),
            KeyCode::Down => Some(MenuStep::Down),
            KeyCode::Home => Some(MenuStep::First),
            KeyCode::End => Some(MenuStep::Last),
            _ => None,
        };
        if let Some(step) = step {
            let selected = menu::step(selected, PowerItem::ALL.len(), step);
            self.power.stage = Some(PowerStage::Menu { selected });
        } else if code == KeyCode::Enter {
            self.pick_power_item(selected);
        } else {
            self.close_power_menu();
        }
    }

    /// Run the menu's entry `index`.
    fn pick_power_item(&mut self, index: usize) {
        match PowerItem::ALL.get(index) {
            Some(PowerItem::Shutdown) => self.start_power_stop(PowerStop::Shutdown),
            Some(PowerItem::Restart) => self.start_power_stop(PowerStop::Restart),
            Some(PowerItem::ForceQuit) => {
                self.power.stage = None;
                self.ask_force_quit();
            }
            None => self.close_power_menu(),
        }
    }

    fn close_power_menu(&mut self) {
        self.power.stage = None;
        self.power.area = None;
    }

    /// The pointer while the power menu is on top: on the menu it lights
    /// and picks entries, and a press off it closes it. The dialogs after
    /// it take only keys.
    pub(super) fn power_mouse(&mut self, mouse: MouseEvent) {
        let Some(PowerStage::Menu { .. }) = self.power.stage else {
            return;
        };
        let (column, row) = (mouse.column, mouse.row);
        let entry = row_at(self.power.area, PowerItem::ALL.len(), column, row);
        match (mouse.kind, entry) {
            (MouseEventKind::Moved, Some(selected)) => {
                self.power.stage = Some(PowerStage::Menu { selected });
            }
            (MouseEventKind::Down(MouseButton::Left), Some(index)) => self.pick_power_item(index),
            (MouseEventKind::Down(_), _) if !contains(self.power.area, column, row) => {
                self.close_power_menu();
            }
            _ => {}
        }
        self.request_redraw();
    }

    /// Esc, or a press off the menu: the menu closes and force quit's
    /// question goes back; a stop under way can't be backed out of.
    pub(super) fn dismiss_power(&mut self) {
        match self.power.stage.clone() {
            Some(PowerStage::Menu { .. }) => self.close_power_menu(),
            Some(PowerStage::ConfirmForceQuit { back }) => self.power.stage = back.map(|b| *b),
            _ => {}
        }
    }
}
