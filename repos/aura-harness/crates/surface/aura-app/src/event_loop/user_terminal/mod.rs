//! The user's terminal in each chat: the TERMINAL tab.
//!
//! On this computer the tab is a real terminal: an interactive shell on a
//! pseudo-terminal that the UI draws and types into ([`live`]). What
//! follows describes the line-at-a-time terminal, which a cloud agent's
//! chat still runs, and the folder both keep.
//!
//! A chat's terminal belongs to that chat's agent, and opens in the
//! folder that agent works in: a channel's terminal is its coordinator's,
//! in the channel's project folder (or `<data_dir>/channels/<slug>`
//! without a project); a member's chat opens in its worktree. That
//! folder is the terminal's *home*.
//!
//! Lines run in the user's own shell ([`aura_exec_tools::run_user_command`]),
//! not as an agent's `run_command`: no allowlist or sandbox applies, and
//! the terminal behaves as one shell session: the folder and the exported
//! variables each line ended with are kept here and the next line starts
//! with them, so `cd`, `export`, `unset` and `cd -` carry over. A line
//! that ends its shell (`exit`), is stopped or times out leaves the
//! terminal as it was before it.
//!
//! When the chat's folder changes (its channel moved to another project)
//! the open terminal moves with it, as an IDE terminal follows its
//! workspace: its next line runs in the new home, and the `cd` and
//! variables of the old one are dropped. Output already shown stays.
//!
//! The folder also survives a restart of the app ([`kept`]), unless the
//! chat's home moved or the folder is gone by then. The variables do
//! not: they may hold secrets and are never written to disk.
//!
//! Each line is bounded by [`COMMAND_TIMEOUT`], and can be stopped with
//! the chat's other commands ([`aura_exec_tools::stop_commands`]).
//!
//! A cloud agent's terminal is the same session on its machine
//! ([`machine`]): its home is the machine's project folder, each line
//! runs there as a command of its own, and the folder and variables it
//! ended with are kept here as a local terminal's are. A terminal whose
//! agent moved between this computer and its machine opens again in its
//! new home, as it does when its home moves: what it had exported on one
//! never reaches the other.

use aura_core_types::AgentId;
use aura_exec_tools::{run_user_command, LiveOutput, ShellEnv, UserCommand, UserCommandRun};
use kept::KeptPlace;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) mod live;
mod machine;

/// Longest a line typed in the terminal may run.
pub(crate) const COMMAND_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// Which computer a terminal's shell is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Machine {
    /// This one
    #[default]
    Here,
    /// The agent's cloud machine
    Cloud,
}

/// Where one chat's terminal is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    /// The computer its shell is on
    pub(crate) machine: Machine,
    /// The chat's folder, which the terminal opened in
    pub(crate) home: PathBuf,
    /// The folder the terminal is in now
    pub(crate) cwd: PathBuf,
    /// The variables its last line ended with exported; `None` before
    /// its first line, which starts with the app's own
    pub(crate) env: Option<ShellEnv>,
}

impl Place {
    /// A terminal just opened in `home`, here.
    #[cfg(test)]
    pub(crate) fn new(home: &Path) -> Self {
        Self::on(Machine::Here, home)
    }

    /// A terminal just opened in `home` on `machine`.
    pub(crate) fn on(machine: Machine, home: &Path) -> Self {
        Self {
            machine,
            home: home.to_path_buf(),
            cwd: home.to_path_buf(),
            env: None,
        }
    }

    /// A terminal opened again in `home` on `machine` after a restart:
    /// in the folder `kept` says it was in, when it was on that machine
    /// with that home then too.
    fn restored(machine: Machine, home: &Path, kept: Option<KeptPlace>) -> Self {
        match kept {
            Some(kept) if kept.home == home && kept.machine == machine => Self {
                cwd: kept.cwd,
                ..Self::on(machine, home)
            },
            _ => Self::on(machine, home),
        }
    }

    /// The terminal as it is with its chat's folder `home` on `machine`:
    /// where it was while both are unchanged, else opened in the new home.
    pub(crate) fn follow(&mut self, machine: Machine, home: &Path) {
        if self.home != home || self.machine != machine {
            *self = Self::on(machine, home);
        }
    }
}

/// The terminals of every chat, by the agent whose chat it is.
#[derive(Debug, Default)]
pub(crate) struct Terminals {
    places: Mutex<HashMap<AgentId, Place>>,
    /// The running shell of each chat on this computer ([`live`])
    live: Mutex<HashMap<AgentId, live::LiveShell>>,
    /// The sessions folder the terminals' folders are kept under; `None`
    /// keeps them in memory only
    kept_under: Option<PathBuf>,
}

/// A line that ran in a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ran {
    /// What it did
    pub(crate) run: UserCommandRun,
    /// The folder the terminal is in after it
    pub(crate) cwd: PathBuf,
}

impl Terminals {
    /// Terminals whose folders are kept under `<data_dir>/sessions`,
    /// beside the session checkpoints, and come back after a restart.
    pub(crate) fn kept_under(data_dir: &Path) -> Self {
        Self {
            places: Mutex::default(),
            live: Mutex::default(),
            kept_under: Some(data_dir.join("sessions")),
        }
    }

    /// The folder `agent`'s terminal is in, its chat working in `home`.
    pub(crate) async fn dir(&self, agent: AgentId, home: &Path) -> PathBuf {
        self.place(agent, Machine::Here, home).await.cwd
    }

    /// Where `agent`'s terminal is, its chat working in `home` on
    /// `machine`. A terminal not asked for since the app started is where
    /// it was kept.
    async fn place(&self, agent: AgentId, machine: Machine, home: &Path) -> Place {
        let kept = match &self.kept_under {
            Some(root) if !self.places.lock().contains_key(&agent) => kept::read(root, agent).await,
            _ => None,
        };
        let mut places = self.places.lock();
        let place = places
            .entry(agent)
            .or_insert_with(|| Place::restored(machine, home, kept));
        place.follow(machine, home);
        place.clone()
    }

    /// Run `line` in `agent`'s terminal, its chat working in `home`, in a
    /// terminal `cols` wide, streaming its output to `output`. The
    /// terminal is in the folder the line ended in afterwards, with the
    /// variables it ended with. A folder removed since the last line
    /// sends the terminal back home.
    ///
    /// # Errors
    /// Why the line couldn't run: no pseudo-terminal, the shell didn't
    /// start, or it ran past [`COMMAND_TIMEOUT`].
    pub(crate) async fn run(
        &self,
        agent: AgentId,
        home: &Path,
        line: &str,
        cols: u16,
        output: LiveOutput,
    ) -> Result<Ran, String> {
        let Place { mut cwd, env, .. } = self.place(agent, Machine::Here, home).await;
        if !tokio::fs::try_exists(&cwd).await.unwrap_or(false) {
            cwd = home.to_path_buf();
        }
        let command = UserCommand {
            line: line.to_string(),
            cwd: cwd.clone(),
            env,
            cols,
            timeout: COMMAND_TIMEOUT,
            owner: agent.to_hex(),
            output,
        };
        let mut run = tokio::task::spawn_blocking(move || run_user_command(&command))
            .await
            .map_err(|e| format!("the terminal's task failed: {e}"))?
            .map_err(|e| e.to_string())?;
        let ended_in = run.cwd.clone().unwrap_or(cwd);
        let at = Place {
            machine: Machine::Here,
            home: home.to_path_buf(),
            cwd: ended_in.clone(),
            env: run.env.take(),
        };
        self.settle(agent, at).await;
        Ok(Ran { run, cwd: ended_in })
    }

    /// Keep `at`'s folder and its variables (when the line reported
    /// them) as where `agent`'s terminal is, unless its home or machine
    /// changed from `at`'s while the line ran: then it is in its new home.
    async fn settle(&self, agent: AgentId, at: Place) {
        let Place {
            machine,
            home,
            cwd,
            env,
        } = at;
        let moved = {
            let mut places = self.places.lock();
            let place = places
                .entry(agent)
                .or_insert_with(|| Place::on(machine, &home));
            if place.home != home || place.machine != machine {
                return;
            }
            if env.is_some() {
                place.env = env;
            }
            let moved = place.cwd != cwd;
            place.cwd.clone_from(&cwd);
            moved
        };
        if let (true, Some(root)) = (moved, &self.kept_under) {
            let place = KeptPlace { machine, home, cwd };
            kept::write(root, agent, &place).await;
        }
    }
}

mod kept;
// The machine is played by a POSIX shell.
#[cfg(test)]
#[cfg(unix)]
pub(crate) mod machine_tests;
#[cfg(test)]
mod tests;
