//! Database connection strings never reach an agent's command: the app
//! that loaded them (`aura_config::env_file`) still reads them, but a
//! command it runs, over pipes or in a terminal, sees none of them.

use super::*;

/// Fake connection strings, as the shell that started the app exports
/// them. None is a real secret.
const FROM_SHELL: [(&str, &str); 2] = [
    (
        "DATABASE_URL",
        "postgres://app:not-a-real-password@db.test:5432/aura",
    ),
    (
        "AURA_DB_TEST_URL",
        "postgres://tester:not-real@db.test:5432/aura_test",
    ),
];

/// A connection string only the `.env` file holds.
const FROM_FILE: (&str, &str) = (
    "AURA_DB_TEST_ADMIN_URL",
    "postgres://admin:not-real@db.test:5432/postgres",
);

/// The `.env` file: a second `DATABASE_URL`, which the shell's beats, a
/// secret only it has, and a setting that is no secret.
fn env_file() -> String {
    let (name, value) = FROM_FILE;
    format!(
        "DATABASE_URL=postgres://other:not-real@elsewhere.test/aura\n\
         {name}={value}\n\
         AURA_DB_MODE=off\n"
    )
}

#[test]
fn an_agents_command_never_sees_the_database_url_the_app_loaded() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join(".env"), env_file()).unwrap();
    std::fs::create_dir(folder.path().join("home")).unwrap();
    // This test binary again, as the app that loads the env and runs the
    // commands, in a folder of its own so no real `.env` is read.
    let inner = format!(
        "{}::with_the_env_loaded_commands_see_no_connection_string",
        module_path!().split_once("::").unwrap().1
    );
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &inner, "--ignored", "--nocapture"])
        .current_dir(folder.path())
        .env("AURA_HOME", folder.path().join("home"))
        .env("AURA_DB_LOADER_TEST", "1")
        .env_remove("AURA_DB_MODE")
        .env_remove(FROM_FILE.0)
        .envs(FROM_SHELL)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains("1 passed"), "the inner test ran: {stdout}");
}

#[test]
#[ignore = "run by an_agents_command_never_sees_the_database_url_the_app_loaded"]
fn with_the_env_loaded_commands_see_no_connection_string() {
    if std::env::var_os("AURA_DB_LOADER_TEST").is_none() {
        return;
    }
    let _ = aura_config::env_file::load();

    // The app still has them: the shell's values first, then the file's.
    for (name, value) in FROM_SHELL.into_iter().chain([FROM_FILE]) {
        assert!(
            aura_config::env_file::var(name).as_deref() == Some(value),
            "the app reads {name}"
        );
        assert!(std::env::var_os(name).is_none(), "{name} left the env");
    }
    assert_eq!(std::env::var("AURA_DB_MODE").as_deref(), Ok("off"));

    let (sandbox, _dir) = create_test_sandbox();
    let piped = cmd_run(&sandbox, "env", &[], None, 5_000).unwrap();
    assert_sees_no_connection_string("over pipes", &piped);
    let script = super::pty::PtyCommand::ShellScript("env");
    if let Some(in_pty) =
        super::pty::cmd_run_in_pty(&sandbox, &script, None, 80, 5_000, &ProcessTags::default())
    {
        assert_sees_no_connection_string("in a terminal", &in_pty.unwrap());
    }
}

/// `result`, a run of `env`, shows the setting but no connection string.
/// Failures name the variable, never its value.
fn assert_sees_no_connection_string(how: &str, result: &ToolResult) {
    let seen = String::from_utf8_lossy(&result.stdout);
    assert!(result.ok, "{how}: the command failed");
    assert!(seen.contains("AURA_DB_MODE=off"), "{how}: the env was read");
    for (name, value) in FROM_SHELL.into_iter().chain([FROM_FILE]) {
        assert!(!seen.contains(name), "{how}: {name} reached the command");
        assert!(!seen.contains(value), "{how}: {name}'s value reached it");
    }
    assert!(!seen.contains("elsewhere.test"), "{how}: the file's URL");
}
