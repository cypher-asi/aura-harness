//! The shell a session runs: the user's own, interactive, reading their
//! rc files, set up to look like xterm and to report its folder.
//!
//! bash and zsh report the folder they are in (OSC 7) after each command
//! through a small rc file of the session's own, which reads the user's
//! first: bash starts with `--rcfile`, zsh with `ZDOTDIR` pointing at a
//! folder whose `.zshenv` and `.zshrc` read the user's and then add the
//! hook, as VS Code's terminal does. fish reports its folder itself.
//! Other shells run as they are; the prompt they draw still shows the
//! folder, only the app doesn't learn it.

use crate::session::SessionConfig;
use portable_pty::CommandBuilder;
use std::path::Path;
use tempfile::TempDir;

/// The OSC 7 hook, in POSIX shell: `file://host/dir`, ended by ST.
const OSC7_FUNCTION: &str = r#"__aura_osc7() { printf '\033]7;file://%s%s\033\\' "${HOSTNAME:-${HOST:-localhost}}" "$PWD"; }"#;

/// The rc file bash reads instead of `~/.bashrc`.
fn bashrc() -> String {
    format!(
        r#"if [ -f "$HOME/.bashrc" ]; then . "$HOME/.bashrc"; fi
{OSC7_FUNCTION}
case ";${{PROMPT_COMMAND:-}};" in
  *";__aura_osc7;"*) ;;
  *) PROMPT_COMMAND="__aura_osc7${{PROMPT_COMMAND:+;$PROMPT_COMMAND}}" ;;
esac
"#
    )
}

/// zsh's `.zshenv` in the session's folder: the user's, then back to the
/// session's folder so its `.zshrc` is read next.
const ZSHENV: &str = r#"__aura_zdotdir="$ZDOTDIR"
ZDOTDIR="${AURA_USER_ZDOTDIR:-$HOME}"
if [ -f "$ZDOTDIR/.zshenv" ]; then . "$ZDOTDIR/.zshenv"; fi
AURA_USER_ZDOTDIR="$ZDOTDIR"
ZDOTDIR="$__aura_zdotdir"
unset __aura_zdotdir
"#;

/// zsh's `.zshrc` in the session's folder: the user's, with `ZDOTDIR`
/// theirs again, then the hook.
fn zshrc() -> String {
    format!(
        r#"ZDOTDIR="${{AURA_USER_ZDOTDIR:-$HOME}}"
unset AURA_USER_ZDOTDIR
if [ -f "$ZDOTDIR/.zshrc" ]; then . "$ZDOTDIR/.zshrc"; fi
{OSC7_FUNCTION}
autoload -Uz add-zsh-hook
add-zsh-hook precmd __aura_osc7
"#
    )
}

/// The shell set up to start, and the folder of its rc files, removed
/// when the session ends.
pub(crate) struct ShellCommand {
    pub(crate) builder: CommandBuilder,
    pub(crate) program: String,
    pub(crate) integration: Option<TempDir>,
}

/// The shell `config` asks for, else the user's.
pub(crate) fn shell_command(config: &SessionConfig) -> ShellCommand {
    let program = config.shell.clone().unwrap_or_else(default_shell);
    let mut builder = CommandBuilder::new(&program);
    builder.cwd(&config.cwd);
    for name in &config.env_remove {
        builder.env_remove(name);
    }
    for (key, value) in &config.env {
        builder.env(key, value);
    }
    terminal_env(&mut builder);
    let integration = integrate(&program, &mut builder);
    ShellCommand {
        builder,
        program,
        integration,
    }
}

/// Look like xterm with true color; the size comes from the terminal,
/// not from variables that would go stale on a resize.
fn terminal_env(builder: &mut CommandBuilder) {
    builder.env("TERM", "xterm-256color");
    builder.env("COLORTERM", "truecolor");
    builder.env("TERM_PROGRAM", "aura");
    builder.env_remove("COLUMNS");
    builder.env_remove("LINES");
}

/// Add the folder hook for `program`, when it is a shell that takes one.
fn integrate(program: &str, builder: &mut CommandBuilder) -> Option<TempDir> {
    let name = Path::new(program).file_name()?.to_str()?;
    match name {
        "bash" => {
            let dir = rc_dir()?;
            let rc = dir.path().join("bashrc");
            std::fs::write(&rc, bashrc()).ok()?;
            builder.arg("--rcfile");
            builder.arg(rc.as_os_str());
            builder.arg("-i");
            Some(dir)
        }
        "zsh" => {
            let dir = rc_dir()?;
            std::fs::write(dir.path().join(".zshenv"), ZSHENV).ok()?;
            std::fs::write(dir.path().join(".zshrc"), zshrc()).ok()?;
            if let Some(user) = builder.get_env("ZDOTDIR").map(ToOwned::to_owned) {
                builder.env("AURA_USER_ZDOTDIR", user);
            }
            builder.env("ZDOTDIR", dir.path().as_os_str());
            builder.arg("-i");
            Some(dir)
        }
        _ => None,
    }
}

/// A folder of the session's own for its rc files, readable by the user
/// alone (tempfile creates it 0700).
fn rc_dir() -> Option<TempDir> {
    tempfile::Builder::new()
        .prefix("aura-terminal-")
        .tempdir()
        .ok()
}

/// The user's shell: `$SHELL`, else bash, else sh. On Windows,
/// `%COMSPEC%`, else PowerShell.
fn default_shell() -> String {
    #[cfg(windows)]
    {
        std::env::var("COMSPEC").unwrap_or_else(|_| "powershell.exe".into())
    }
    #[cfg(not(windows))]
    {
        std::env::var("SHELL")
            .ok()
            .filter(|shell| !shell.trim().is_empty())
            .unwrap_or_else(|| {
                if Path::new("/bin/bash").exists() {
                    "/bin/bash".into()
                } else {
                    "/bin/sh".into()
                }
            })
    }
}
