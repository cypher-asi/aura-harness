//! The user's terminal in each chat: the TERMINAL tab.
//!
//! A chat's terminal belongs to that chat's agent, and opens in the
//! folder that agent works in: a channel's terminal is its coordinator's,
//! in the channel's project folder (or `<data_dir>/channels/<slug>`
//! without a project); a member's chat opens in its worktree. That
//! folder is the terminal's *home*.
//!
//! Lines run in the user's own shell ([`aura_exec_tools::run_user_command`]),
//! not as an agent's `run_command`: no allowlist or sandbox applies, and
//! `cd` carries over to the next line, as the folder each line ended in
//! is kept here. When the chat's folder changes (its channel moved to
//! another project) the open terminal moves with it, as an IDE terminal
//! follows its workspace: its next line runs in the new home and a `cd`
//! made in the old one is dropped. Output already shown stays.
//!
//! Each line is bounded by [`COMMAND_TIMEOUT`], and can be stopped with
//! the chat's other commands ([`aura_exec_tools::stop_commands`]).

use aura_core_types::AgentId;
use aura_exec_tools::{run_user_command, LiveOutput, UserCommand, UserCommandRun};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Longest a line typed in the terminal may run.
pub(crate) const COMMAND_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// Where one chat's terminal is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    /// The chat's folder, which the terminal opened in
    pub(crate) home: PathBuf,
    /// The folder the terminal is in now
    pub(crate) cwd: PathBuf,
}

impl Place {
    /// A terminal just opened in `home`.
    pub(crate) fn new(home: &Path) -> Self {
        Self {
            home: home.to_path_buf(),
            cwd: home.to_path_buf(),
        }
    }

    /// The terminal as it is with its chat's folder `home`: where it was
    /// while that is unchanged, else moved to the new home.
    pub(crate) fn follow(&mut self, home: &Path) {
        if self.home != home {
            *self = Self::new(home);
        }
    }
}

/// The terminals of every chat, by the agent whose chat it is.
#[derive(Debug, Default)]
pub(crate) struct Terminals {
    places: Mutex<HashMap<AgentId, Place>>,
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
    /// The folder `agent`'s terminal is in, its chat working in `home`.
    pub(crate) fn dir(&self, agent: AgentId, home: &Path) -> PathBuf {
        let mut places = self.places.lock();
        let place = places.entry(agent).or_insert_with(|| Place::new(home));
        place.follow(home);
        place.cwd.clone()
    }

    /// Run `line` in `agent`'s terminal, its chat working in `home`, in a
    /// terminal `cols` wide, streaming its output to `output`. The
    /// terminal is in the folder the line ended in afterwards. A folder
    /// removed since the last line sends the terminal back home.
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
        let mut cwd = self.dir(agent, home);
        if !tokio::fs::try_exists(&cwd).await.unwrap_or(false) {
            cwd = home.to_path_buf();
        }
        let command = UserCommand {
            line: line.to_string(),
            cwd: cwd.clone(),
            cols,
            timeout: COMMAND_TIMEOUT,
            owner: agent.to_hex(),
            output,
        };
        let run = tokio::task::spawn_blocking(move || run_user_command(&command))
            .await
            .map_err(|e| format!("the terminal's task failed: {e}"))?
            .map_err(|e| e.to_string())?;
        let ended_in = run.cwd.clone().unwrap_or(cwd);
        self.settle(agent, home, &ended_in);
        Ok(Ran { run, cwd: ended_in })
    }

    /// Keep `cwd` as where `agent`'s terminal is, unless its home moved
    /// from `home` while the line ran: then it is in its new home.
    fn settle(&self, agent: AgentId, home: &Path, cwd: &Path) {
        let mut places = self.places.lock();
        let place = places.entry(agent).or_insert_with(|| Place::new(home));
        if place.home == home {
            place.cwd = cwd.to_path_buf();
        }
    }
}

#[cfg(test)]
mod tests;
