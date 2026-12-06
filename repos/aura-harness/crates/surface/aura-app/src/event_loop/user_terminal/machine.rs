//! A cloud agent's terminal: lines run on its machine, as commands of
//! their own, and the session between them is kept here
//! ([`aura_exec_tools::MachineLine`]).

use super::{Machine, Place, Ran, Terminals};
use aura_core_types::AgentId;
use aura_engine_cloud::ExecOutput;
use aura_exec_tools::MachineLine;
use std::future::Future;
use std::path::{Path, PathBuf};

/// At most this many bytes of a line's stderr are shown.
const STDERR_SHOWN: usize = 4000;

impl Terminals {
    /// The folder `agent`'s terminal is in on its cloud machine, whose
    /// project folder is `home`.
    pub(crate) async fn cloud_dir(&self, agent: AgentId, home: &Path) -> PathBuf {
        self.place(agent, Machine::Cloud, home).await.cwd
    }

    /// Run `line` in `agent`'s terminal on its cloud machine, whose
    /// project folder is `home`: `exec` runs a command there (in `home`)
    /// with the stdin it is given. The terminal is in the folder the line
    /// ended in afterwards, with the variables it ended with; a line that
    /// ended its shell leaves it as it was.
    ///
    /// # Errors
    /// Why the line couldn't run on the machine, as `exec` says.
    pub(crate) async fn run_on_machine<Exec, Fut>(
        &self,
        agent: AgentId,
        home: &Path,
        line: &str,
        exec: Exec,
    ) -> Result<Ran, String>
    where
        Exec: FnOnce(String, Vec<u8>) -> Fut,
        Fut: Future<Output = Result<ExecOutput, String>>,
    {
        let Place { cwd, env, .. } = self.place(agent, Machine::Cloud, home).await;
        let away = (cwd != home).then_some(cwd.as_path());
        let machine_line = MachineLine::new(line, away, env.as_ref());
        let out = exec(machine_line.command().to_string(), machine_line.stdin()).await?;
        let mut run =
            machine_line.finish(out.exit_code, &out.stdout, &out.stderr_tail(STDERR_SHOWN));
        let ended_in = run.cwd.clone().unwrap_or(cwd);
        let at = Place {
            machine: Machine::Cloud,
            home: home.to_path_buf(),
            cwd: ended_in.clone(),
            env: run.env.take(),
        };
        self.settle(agent, at).await;
        Ok(Ran { run, cwd: ended_in })
    }
}
