---
name: Cloud terminal keeps shell state
overview: Make a cloud member's TERMINAL tab carry `cd` and exported variables between commands, and keep its folder across a restart, by running each line through RUS598's terminal state (`Terminals`, `ShellEnv`, `terminal.json`) on the member's machine. Cloud commands also go into the chat notes the way local ones do.
created_at: 2026-12-06T08:20:22Z
author: 3ff1f3ae6a0dbdfdd04ef9d81e5a15d905f6abc897908dc2a889d94c4eaf8747
model: claude/claude-opus-5-5
machine: aura-rus613-3ff1
todos:
- id: machine-line
  content: 'aura-exec-tools: MachineLine launcher/script/finish and ShellEnv::exports, with tests'
  status: pending
- id: hub-exec
  content: 'aura-engine-cloud: CloudHub::exec_with_input with stdin and timeout'
  status: pending
- id: terminals-cloud
  content: 'aura-app Terminals: Machine on Place/KeptPlace, cloud_dir, run_on_machine, tests'
  status: pending
- id: notes-override
  content: 'aura-app chat_notes: cfg(test) thread-local override for tests'
  status: pending
- id: cloud-submit
  content: Wire cloud submit terminal.rs and send_sandbox_root to Terminals and chat notes
  status: pending
- id: app-tests
  content: 'aura-app member_terminal and terminal_tests: carry-over, restart, notes'
  status: pending
- id: ui-tests
  content: TUI and desktop tests for a cloud member's cd prompt and reload
  status: pending
- id: ship
  content: Changelog, fmt, clippy, tests, file-size check, git_ship
  status: pending
---

# Cloud terminal keeps shell state

Make a cloud member's TERMINAL tab carry `cd` and exported variables between commands, and keep its folder across a restart, by running each line through RUS598's terminal state (`Terminals`, `ShellEnv`, `terminal.json`) on the member's machine. Cloud commands also go into the chat notes the way local ones do.

## Todos

- [ ] aura-exec-tools: MachineLine launcher/script/finish and ShellEnv::exports, with tests
- [ ] aura-engine-cloud: CloudHub::exec_with_input with stdin and timeout
- [ ] aura-app Terminals: Machine on Place/KeptPlace, cloud_dir, run_on_machine, tests
- [ ] aura-app chat_notes: cfg(test) thread-local override for tests
- [ ] Wire cloud submit terminal.rs and send_sandbox_root to Terminals and chat notes
- [ ] aura-app member_terminal and terminal_tests: carry-over, restart, notes
- [ ] TUI and desktop tests for a cloud member's cd prompt and reload
- [ ] Changelog, fmt, clippy, tests, file-size check, git_ship

<!-- end of generated header: edit below -->

## How it works today

Local lines (RUS598, q1306) run through `Terminals` in `crates/surface/aura-app/src/event_loop/user_terminal/`. Each agent has a `Place`: its home, its current folder and its `ShellEnv`. The wrapper in `aura-exec-tools/src/fs_tools/cmd/user_terminal.rs` writes `pwd` and `env -0` after the line. `settle` keeps the result and saves the folder to `sessions/<agent>/terminal.json` (`kept.rs`). `run_command.rs` records the line and its folder with `chat_notes::record_command`.

Cloud lines (RUS604, q1310) go through `event_loop/cloud/submit/terminal.rs`. They call `CloudHub::exec(agent, line)`, which runs `cd "$AURA_WORKSPACE" && <line>` in a fresh shell. Nothing is kept and nothing goes to the chat notes. Activation also always sets the cloud prompt to `/workspace` (`agents/activate.rs`, `send_sandbox_root`).

## The remote line, built on ShellEnv

A new module, `aura-exec-tools/src/fs_tools/cmd/machine_terminal.rs`, adds `MachineLine`. It is the remote version of the local wrapper and uses the same `ShellEnv`, `NOT_CARRIED` and POSIX-shell rule. It is exported from `lib.rs` next to `UserCommand`.

- `MachineLine::new(line, cwd: Option<&Path>, env: Option<&ShellEnv>)` builds two things: a fixed launcher command and a script sent as stdin. Values travel in stdin rather than the command string, so secrets stay out of command logs and non-UTF-8 values survive.
- The launcher works in the same `&&` chain that `cd "$AURA_WORKSPACE" &&` starts. It writes stdin to a `mktemp` file (mode 0600) and `cd`s to the kept folder, staying in the workspace if that folder is gone. It picks `$SHELL` when it is a POSIX shell, else `/bin/sh`. It runs the script with stdin from `/dev/null`, under `env -i PWD="$PWD"` when there is a kept env. Then it removes the file and exits with the line's status.
- The script first deletes itself (`rm -f -- "$0"`). It then restores the env with `export 'NAME'='value'` lines from a new `ShellEnv::exports()`. That function skips names that aren't identifiers and `PWD`, which the shell sets itself, and hides errors from these lines. Next come the user's line and `__aura_status=$?`. Last it prints a per-run uuid marker, `pwd`, a NUL and `command env -0`, then exits with the saved status.
- `MachineLine::finish(exit_code, stdout, stderr)` returns a `UserCommandRun`. The output is the stdout before the last marker, followed by stderr. `cwd` and `env` are parsed after the marker with `ShellEnv::parse`; with no marker (`exit`, `exec`) both are `None`, as locally. `stopped` is false.

Unit tests under `fs_tools/cmd/tests/machine_terminal.rs` run the launcher with a local `sh -c` and stdin on unix. They check that `cd`, `export`, `unset` and `cd -` carry over and that `exit` reports no state. They also check that output before the marker is exact, that values containing quotes and newlines round-trip, and that a variable outside the kept env is dropped. A pure test covers `exports()` quoting and skipping.

## The hub call

In `aura-engine-cloud/src/hub/machines.rs`, add `CloudHub::exec_with_input(agent, command, stdin, timeout)`. It keeps the same wake, `begin_work` guard and `cd "$AURA_WORKSPACE" &&` prefix. The existing `exec` calls it with no stdin and 600 s, so its behaviour does not change.

## One terminal per chat, here or on its machine

In `user_terminal/mod.rs`, `Place` gains `machine: Machine` (`Here` or `Cloud`). `follow` resets the terminal when the home or the machine changes. This way a local env never reaches a cloud machine, and a cloud one never comes back here. `KeptPlace` gains `#[serde(default)] machine`, so older `terminal.json` files read as `Here`. `kept::read` checks that the folder exists only for `Here`.

The local `dir`/`run` signatures and behaviour stay exactly the same. A new `user_terminal/machine.rs` adds:

- `cloud_dir(agent, home)`, which returns the folder the cloud terminal is in, or the one kept from before a restart.
- `run_on_machine(agent, home, line, exec)`. It takes the `Place`, passes `cwd` only when it differs from home, and calls `exec(command, stdin)`, a closure returning `Result<ExecOutput, String>`. It finishes with `MachineLine::finish` (stderr capped at 4000 bytes, as now) and `settle`s with `Machine::Cloud`. The home is `aura_engine_cloud::machine_env::WORKSPACE_DIR`.

The env stays in memory only, as locally. New tests in `user_terminal/machine_tests.rs` run the closure as a local `sh`. They check carry-over, the restart (folder kept, variables not, nothing secret written), and that switching machines drops the folder and the env.

## Wiring the cloud submit path

`cloud/submit/terminal.rs::run_command` becomes async. It builds `AgentUi` with `with_shown(record_panel)`, reads `terminals.cloud_dir` and calls `chat_notes::record_command(agent, line, dir)` before spawning. Inside the task it runs `run_on_machine` through `hub.exec_with_input(.., COMMAND_TIMEOUT)`. On success it sends `SetShellDir(ran.cwd)` if shown, then `CommandFinished` with the same `shown_output` as local (made `pub(crate)` in `run_command.rs`), then `Complete`. A failure ends as `aura: <why>`. `refuse_command` does not change.

`send_sandbox_root` sends `terminals.cloud_dir(active, /workspace)` as the shell dir for cloud agents, so the prompt shows the kept folder after a switch or restart. Module docs in `terminal.rs` and `user_terminal/mod.rs` are updated.

`chat_notes` is a process-global `OnceLock`. To test it without polluting other tests, add a `#[cfg(test)]` thread-local override that `record`, `record_command` and `with_notes` check first. Tests install it with a guard.

## Tests by surface

- **aura-app:** `event_loop/tests/member_terminal.rs` uses a fake exec handler that runs the launcher through a local `sh` with `AURA_WORKSPACE` set to a temp dir, in place of the string matches. It checks that `echo hi` still works and that `echo nope >&2; false` shows exit 1. It also checks that `cd sub && export AURA_T=1`, then `pwd; echo $AURA_T`, prints the sub folder and `1`, with `SetShellDir` following. The cloud command and its folder must be in the chat notes. A second `Terminals::kept_under` (a restart) must open in `sub`. `terminal_tests.rs` is updated for the new output path.
- **TUI:** `aura-ui-terminal/src/app/tests/channel_member_chat.rs` puts a member in the cloud and types `cd src`. The session answers with `SetShellDir("/workspace/src")`. The prompt must now name `src` while the typed line keeps its `workspace` prompt, and a reloaded conversation with `command_dir` must show each line at its folder.
- **Desktop:** `aura-desktop/src/shell/pointer/tests/member_terminal.rs` runs the same flow drawn for a cloud member: the shown text has the new prompt and the earlier line's prompt.

## Decisions

- **Chat notes keep the command line and its folder, not the output.** That is exactly what local notes keep today: `Note::Command` has no output, and a reloaded local chat shows commands with empty output. Keeping output for both would change local terminals, which the task says must not change. This is reported back to COO2 as a possible follow-up.
- Exported variables stay in memory only for cloud too. The temp script on the machine is 0600 and deleted as soon as the shell opens it.
- Cloud lines get the local 30-minute `COMMAND_TIMEOUT` instead of 600 s. They still can't be stopped mid-run, as before this change.
- Moving an agent between this computer and the cloud resets its terminal to the new home, the way a project move does.

## Finishing

Add `repos/aura-harness/changelog.d/cloud-terminal-keep-shell-state-rus613.md`. From `repos/aura-harness`, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, the tests of the four touched crates and `bash scripts/check_file_size.sh`. Then `git_ship`.
