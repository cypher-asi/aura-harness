//! The live shells of the TERMINAL tabs: one interactive shell per chat
//! on this computer, on a real pseudo-terminal ([`aura_exec_pty`]).
//!
//! The UI asks for a chat's shell when its tab shows
//! ([`TerminalRequest::Open`]). It starts in the folder the terminal is
//! in ([`Terminals::dir`]) and is handed to the UI, which from then on
//! writes keys to it and draws its screen itself; nothing of it passes
//! through the event loop but the note that its screen changed. The
//! folder the shell reports (OSC 7) becomes the terminal's folder and is
//! kept for the next start of the app, as a line's folder was.
//!
//! A chat whose agent runs on a cloud machine has no shell here: it keeps
//! running lines one at a time on the machine ([`super::machine`]).
//! A shell that exited starts again the next time it is asked for. When
//! the chat's folder moves, the shell of the old one ends and a new one
//! starts in the new folder.

use super::{Machine, Place, Terminals};
use crate::event_loop::LoopState;
use aura_core_types::AgentId;
use aura_exec_pty::{Session, SessionConfig, SessionEvents, Size};
use aura_ui::events::{TerminalRequest, TerminalUpdate};
use aura_ui::UiCommand;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use tokio::sync::mpsc;
use tracing::{debug, info};

/// A chat's running shell and the home it opened for.
#[derive(Debug)]
pub(crate) struct LiveShell {
    session: Session,
    home: PathBuf,
}

/// Answer the UI's `request` for a chat's shell.
pub(crate) async fn handle(state: &LoopState<'_>, request: TerminalRequest) {
    let TerminalRequest::Open {
        agent_id,
        cols,
        rows,
    } = request;
    let update = match open(state, &agent_id, Size::new(cols, rows)).await {
        Ok(session) => TerminalUpdate::Attach { agent_id, session },
        Err(why) => {
            info!(agent = %agent_id, %why, "The chat's terminal runs lines one at a time");
            TerminalUpdate::Unavailable { agent_id }
        }
    };
    let _ = state.commands.send(UiCommand::Terminal(update)).await;
}

/// The shell of `agent_id`'s chat, started when it has none running.
async fn open(state: &LoopState<'_>, agent_id: &str, size: Size) -> Result<Session, String> {
    let agent = AgentId::from_hex(agent_id).map_err(|e| e.to_string())?;
    if let Some(why) = crate::event_loop::cloud_mode::refused_here(&state.hub) {
        return Err(why.into());
    }
    if state.cloud.machine_of(agent).is_some() {
        return Err("its agent runs on a cloud machine".into());
    }
    let home = match state.kernel_for(agent) {
        Some(kernel) => kernel.agent_workspace(),
        None => state
            .terminals
            .home_here(agent)
            .ok_or("its folder isn't known yet")?,
    };
    state
        .terminals
        .open_live(agent, &home, size, state.commands.clone())
        .await
}

impl Terminals {
    /// The home of `agent`'s terminal on this computer, when it is known.
    fn home_here(&self, agent: AgentId) -> Option<PathBuf> {
        let places = self.places.lock();
        let place = places.get(&agent)?;
        (place.machine == Machine::Here).then(|| place.home.clone())
    }

    /// The running shell of `agent`'s chat, working in `home`, made
    /// `size`; one is started in the terminal's folder when none runs.
    ///
    /// # Errors
    /// Why no shell could start.
    pub(crate) async fn open_live(
        self: &Arc<Self>,
        agent: AgentId,
        home: &Path,
        size: Size,
        commands: mpsc::Sender<UiCommand>,
    ) -> Result<Session, String> {
        if let Some(session) = self.running(agent, home) {
            session.resize(size);
            return Ok(session);
        }
        let mut cwd = self.place(agent, Machine::Here, home).await.cwd;
        if !tokio::fs::try_exists(&cwd).await.unwrap_or(false) {
            cwd = home.to_path_buf();
        }
        let mut config = SessionConfig::new(cwd, size);
        config.env_remove = supervisor_vars();
        let events = Arc::new(LiveEvents {
            commands,
            agent,
            home: home.to_path_buf(),
            terminals: Arc::downgrade(self),
            runtime: tokio::runtime::Handle::current(),
        });
        let session = tokio::task::spawn_blocking(move || Session::spawn(&config, events))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        info!(%agent, pid = ?session.pid(), "Started the chat's shell");
        let shell = LiveShell {
            session: session.clone(),
            home: home.to_path_buf(),
        };
        if let Some(old) = self.live.lock().insert(agent, shell) {
            old.session.kill();
        }
        Ok(session)
    }

    /// `agent`'s shell when it runs, for `home`. One for another home
    /// ends: the chat's folder moved.
    fn running(&self, agent: AgentId, home: &Path) -> Option<Session> {
        let mut live = self.live.lock();
        let shell = live.get(&agent)?;
        if shell.home == home && shell.session.is_running() {
            return Some(shell.session.clone());
        }
        if let Some(gone) = live.remove(&agent) {
            gone.session.kill();
        }
        None
    }

    /// End every chat's shell.
    pub(crate) fn end_live(&self) {
        for (_, shell) in self.live.lock().drain() {
            shell.session.kill();
        }
    }
}

impl Drop for Terminals {
    fn drop(&mut self) {
        self.end_live();
    }
}

/// The app's variables a shell of the user's must not see: the desktop
/// supervisor's, so an `aura` started in it isn't taken for the
/// supervised app.
fn supervisor_vars() -> Vec<String> {
    aura_exec_tools::supervisor_env::supervisor_vars()
        .into_iter()
        .filter_map(|name| name.into_string().ok())
        .collect()
}

/// What a chat's shell reports, passed on to the UI and the terminal's
/// kept folder. Called on the shell's own threads.
struct LiveEvents {
    commands: mpsc::Sender<UiCommand>,
    agent: AgentId,
    home: PathBuf,
    terminals: Weak<Terminals>,
    runtime: tokio::runtime::Handle,
}

impl SessionEvents for LiveEvents {
    fn changed(&self) {
        // The shell's own thread, never the runtime's: waiting here when
        // the UI is behind holds the shell's output back, as a terminal
        // does.
        let update = UiCommand::Terminal(TerminalUpdate::Changed);
        if self.commands.blocking_send(update).is_err() {
            debug!(agent = %self.agent, "The UI is gone; the chat's shell goes unseen");
        }
    }

    fn cwd_changed(&self, dir: &Path) {
        let Some(terminals) = self.terminals.upgrade() else {
            return;
        };
        let at = Place {
            machine: Machine::Here,
            home: self.home.clone(),
            cwd: dir.to_path_buf(),
            env: None,
        };
        let agent = self.agent;
        self.runtime
            .spawn(async move { terminals.settle(agent, at).await });
    }
}

#[cfg(test)]
mod tests;
