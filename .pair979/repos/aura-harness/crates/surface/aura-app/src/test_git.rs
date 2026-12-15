//! Git for the crate's tests, cut off from the machine's git config.
//!
//! A test's git must behave the same on every machine. Neither the
//! user's system or global config (signing, hooks, an invalid value) nor
//! config the command that started the tests passed down through the
//! environment (`GIT_CONFIG_COUNT`, `GIT_CONFIG_PARAMETERS`; an agent's
//! `run_command` sets some) may decide whether a fixture can commit or
//! push. Test helpers start git with [`command`]; the crate's own git
//! runs apply [`isolate`] or [`isolate_async`] under `cfg(test)`, before
//! their own settings, so theirs still win.

/// What every test git run is given: no system or global config, and a
/// fixed identity, as config, so a run's `GIT_AUTHOR_*` or `-c` still
/// wins. `GIT_CONFIG_COUNT` replaces any inherited command config.
const ENV: [(&str, &str); 7] = [
    ("GIT_CONFIG_NOSYSTEM", "1"),
    // Git's documented way to read no global config (Git for Windows maps
    // it to `nul`).
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_CONFIG_COUNT", "2"),
    ("GIT_CONFIG_KEY_0", "user.name"),
    ("GIT_CONFIG_VALUE_0", "t"),
    ("GIT_CONFIG_KEY_1", "user.email"),
    ("GIT_CONFIG_VALUE_1", "t@t"),
];

/// Inherited variables that would add config of the parent's.
const REMOVED: [&str; 1] = ["GIT_CONFIG_PARAMETERS"];

/// `git`, cut off from the machine's config; add the arguments to run it.
pub(crate) fn command() -> std::process::Command {
    let mut git = std::process::Command::new("git");
    isolate(&mut git);
    git
}

/// Cut `command` off from the machine's git config.
pub(crate) fn isolate(command: &mut std::process::Command) {
    for name in REMOVED {
        command.env_remove(name);
    }
    command.envs(ENV);
}

/// [`isolate`] for a tokio command.
pub(crate) fn isolate_async(command: &mut tokio::process::Command) {
    for name in REMOVED {
        command.env_remove(name);
    }
    command.envs(ENV);
}

mod tests {
    #[test]
    fn a_bad_inherited_setting_does_not_reach_a_tests_git() {
        let dir = tempfile::tempdir().unwrap();
        let run = |args: &[&str]| {
            let mut git = std::process::Command::new("git");
            // What an agent's `run_command` once passed down: a value git
            // refuses as soon as a push reads it.
            git.env("GIT_CONFIG_PARAMETERS", "'push.followtags'='use-git_ship'")
                .env("GIT_CONFIG_COUNT", "5")
                .env("GIT_CONFIG_KEY_4", "push.followTags")
                .env("GIT_CONFIG_VALUE_4", "use-git_ship");
            super::isolate(&mut git);
            git.current_dir(dir.path()).args(args).output().unwrap()
        };
        assert!(run(&["init", "-q", "--bare", "origin.git"])
            .status
            .success());
        let follow_tags = run(&[
            "--git-dir=origin.git",
            "config",
            "--type=bool",
            "--get",
            "push.followTags",
        ]);
        assert_eq!(follow_tags.status.code(), Some(1), "unset, not invalid");
        let name = run(&["--git-dir=origin.git", "config", "user.name"]);
        assert_eq!(String::from_utf8_lossy(&name.stdout).trim(), "t");
    }
}
