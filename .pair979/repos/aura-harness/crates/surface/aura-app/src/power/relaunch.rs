//! Starting the app again after a Restart: the same executable, with the
//! same arguments, in the folder it was started in.
//!
//! On Unix the new app replaces this process (`exec`), keeping its pid,
//! so the data directory's locks are never held by two apps at once:
//! every file Rust opens is closed on `exec`. Elsewhere the new app is
//! started and this one exits right after.

use std::ffi::OsString;
use std::path::PathBuf;

/// What a restart starts, captured when the app started, before the
/// desktop moves into its workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relaunch {
    pub exe: PathBuf,
    /// The arguments after the program's name
    pub args: Vec<OsString>,
    /// The folder the app was started in
    pub cwd: PathBuf,
}

impl Relaunch {
    /// The running app's executable, arguments and folder.
    ///
    /// # Errors
    ///
    /// When the executable's path or the current folder can't be read.
    pub fn capture() -> std::io::Result<Self> {
        Ok(Self {
            exe: undeleted(std::env::current_exe()?),
            args: std::env::args_os().skip(1).collect(),
            cwd: std::env::current_dir()?,
        })
    }

    /// The command that starts the app again, with the secrets this app
    /// holds out of its environment (`aura_config::env_file::restart_env`).
    #[must_use]
    pub fn command(&self) -> std::process::Command {
        let mut command = std::process::Command::new(&self.exe);
        command.args(&self.args).current_dir(&self.cwd);
        for (name, value) in aura_config::env_file::restart_env() {
            command.env(name, value.as_str());
        }
        command
    }

    /// Start the app again in place of this process. Returns only when
    /// that failed; elsewhere than Unix, also once the new app started,
    /// and the caller then exits.
    ///
    /// # Errors
    ///
    /// Why the new app could not be started.
    pub fn exec(&self) -> std::io::Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            Err(self.command().exec())
        }
        #[cfg(not(unix))]
        {
            self.command().spawn().map(drop)
        }
    }
}

/// `exe` without the ` (deleted)` Linux adds to the path of a running
/// executable whose file was replaced, as a rebuild replaces it.
pub(super) fn undeleted(exe: PathBuf) -> PathBuf {
    match exe
        .to_str()
        .and_then(|path| path.strip_suffix(" (deleted)"))
    {
        Some(path) => PathBuf::from(path),
        None => exe,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_starts_the_same_program_with_its_arguments_where_it_started() {
        let relaunch = Relaunch {
            exe: PathBuf::from("/src/target/debug/aura"),
            args: vec![OsString::from("--theme"), OsString::from("matrix")],
            cwd: PathBuf::from("/home/me/project"),
        };
        let command = relaunch.command();
        assert_eq!(command.get_program(), "/src/target/debug/aura");
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, ["--theme", "matrix"]);
        assert_eq!(
            command.get_current_dir(),
            Some(std::path::Path::new("/home/me/project"))
        );
    }

    #[test]
    fn a_replaced_executable_is_started_by_its_path() {
        assert_eq!(
            undeleted(PathBuf::from("/t/debug/aura (deleted)")),
            PathBuf::from("/t/debug/aura")
        );
        assert_eq!(
            undeleted(PathBuf::from("/t/debug/aura")),
            PathBuf::from("/t/debug/aura")
        );
    }

    #[test]
    fn capture_reads_this_process() {
        let relaunch = Relaunch::capture().unwrap();
        assert_eq!(relaunch.cwd, std::env::current_dir().unwrap());
        assert!(relaunch.exe.is_absolute());
    }
}
