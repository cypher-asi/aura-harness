---
name: 'Channel terminal: the user''s own shell, in the channel''s folder'
overview: Give the chat's TERMINAL tab a real user shell that starts in the chat's folder (a channel's project folder, or its channel folder), follows a folder change, and keeps `cd` between commands, run outside the agents' kernel so the agents' `run_command` policy and allowlist stay exactly as they are.
created_at: 2026-12-06T01:41:57Z
author: cf9aa8609b32668b5ac76d02987f2cd814134827aed9594fa1d869fd56931f8d
model: claude/claude-opus-5-5
machine: aura-rus525-cf9a
todos:
- id: exec-runner
  content: 'aura-exec-tools: split pty core, add user_terminal::run_user_command with cwd tracking, tests'
  status: pending
- id: ui-prompt
  content: aura-ui SetShellDir variant; aura-ui-terminal prompt for_dir and handling, tests
  status: pending
- id: app-terminals
  content: 'aura-app: Terminals store, LoopState field, Task::Command, run_user_command rewrite, send_sandbox_root sends SetShellDir'
  status: pending
- id: app-notes
  content: 'aura-app: chat_notes console split and Command note'
  status: pending
- id: app-tests
  content: 'aura-app tests: Place::follow, allowlist still refuses agent cd, channel_terminal event-loop tests'
  status: pending
- id: checks-ship
  content: Changelog entry, fmt, clippy, crate tests, file-size check, git_ship
  status: pending
---

# Channel terminal: the user's own shell, in the channel's folder

Give the chat's TERMINAL tab a real user shell that starts in the chat's folder (a channel's project folder, or its channel folder), follows a folder change, and keeps `cd` between commands, run outside the agents' kernel so the agents' `run_command` policy and allowlist stay exactly as they are.

## Todos

- [ ] aura-exec-tools: split pty core, add user_terminal::run_user_command with cwd tracking, tests
- [ ] aura-ui SetShellDir variant; aura-ui-terminal prompt for_dir and handling, tests
- [ ] aura-app: Terminals store, LoopState field, Task::Command, run_user_command rewrite, send_sandbox_root sends SetShellDir
- [ ] aura-app: chat_notes console split and Command note
- [ ] aura-app tests: Place::follow, allowlist still refuses agent cd, channel_terminal event-loop tests
- [ ] Changelog entry, fmt, clippy, crate tests, file-size check, git_ship

<!-- end of generated header: edit below -->

## Why both problems happen

**Wrong folder on the prompt.** The prompt `[n3o@arch-aura aura-harness]$` is built once, when the UI starts, from the app process's own working directory (`shell_prompt::detect()` in `crates/ui/aura-ui-terminal/src/app/shell_prompt.rs` reads `std::env::current_dir()`). Nothing ever tells the UI which folder a chat's terminal is in, so every channel, new or moved, shows the folder `aura` was launched from. The commands themselves did not run there: a typed command becomes `Work::Command` for the agent on screen (in a channel, its coordinator) and runs in that agent's kernel workspace, the folder its session was opened in. The terminal has no folder of its own; it borrows whichever agent session is on screen, and `cd` never sticks (each command is a separate process), so the user can never move it. I can't see the user's machine, so I can't tell whether `zer0` holds only `docs`; the report will say so.

**`cd` refused.** `run_user_command` in `crates/surface/aura-app/src/event_loop/run_command.rs` turns the typed line into a `run_command` `ToolProposal` (source `user`) and runs it through `Kernel::process_dequeued`. That calls the agents' `CmdRunTool`, whose `enforce_command_policy` checks `ToolConfig::command.binary_allowlist` (`fs_tools/cmd/policy.rs`). `cd ..` has no shell syntax, so `command_args` sends it as `program: "cd"`, and the allowlist refuses it: `forbidden: program 'cd' is not present in ToolConfig::command.binary_allowlist`.

## The fix: a user terminal beside the kernel, not inside it

Typed commands stop going through the kernel. Agents' tool calls keep the current path unchanged: `CmdRunTool`, policy, allowlist, confinement, push guard and record entries. The kernel and the policy code are not edited. `task_check`, which still uses `process_user_proposal`, also stays as it is.

### aura-exec-tools: run a line in the user's shell

- Move `fs_tools/cmd/pty.rs` to `pty/mod.rs` with its tests in `pty/tests.rs`, keeping it under 500 lines. Split out a `run_in_pty(builder, label, cols, timeout_ms, tags) -> Option<Result<Finished, ToolError>>` core that opens the terminal, spawns, waits, captures and registers for stopping. Also split `apply_terminal_env` into `display_env` (TERM, COLUMNS, LINES, colors, pagers, `GIT_TERMINAL_PROMPT`) plus the agent-only extras: push block, build-job limit, cloud build env and vault env. `cmd_run_in_pty` keeps its behaviour on top of these. The existing pty tests must pass unchanged.
- Add `fs_tools/cmd/user_terminal.rs`, re-exported from `fs_tools` and `lib.rs`:

```rust
pub struct UserCommand { pub line: String, pub cwd: PathBuf, pub cols: u16,
    pub timeout: Duration, pub owner: String /* agent hex, for stop_commands */,
    pub output: LiveOutput }
pub struct UserCommandRun { pub output: String, pub exit_code: i32,
    pub stopped: bool, pub cwd: Option<PathBuf> }
pub fn run_user_command(command: &UserCommand) -> Result<UserCommandRun, ToolError> // blocking
```

- On Unix the line runs as `<shell> -c "<color functions>\n<line>\n__aura_status=$?\npwd >\"$AURA_TERMINAL_CWD_FILE\" 2>/dev/null\nexit $__aura_status"` in a pseudo-terminal at `cwd`. The shell is `$SHELL` when it is bash, zsh, sh, dash or ksh, and `sh` otherwise. The color functions are the Linux-only `ls() { command ls --color=auto "$@"; }` family for the programs in `COLOR_AUTO_PROGRAMS`, so `ls` keeps its colors. The cwd file is a uuid-named path under the temp dir, read and then removed by a drop guard. `cwd` is `None` when the line exits early. On Windows the line runs as `cmd.exe /C`, with no cwd tracking. No allowlist, sandbox, push guard or agent env tags apply.
- Add tests in `fs_tools/cmd/tests/user_terminal.rs`: `cd sub` reports `cwd` = `sub`; `pwd` runs in the given cwd; a builtin and a program outside the allowlist run; the exit code and output are kept; a line that `exit`s leaves `cwd` as `None`; and a table test for the shell pick.

### aura-ui / aura-ui-terminal: the prompt follows the terminal

- In `crates/ui/aura-ui/src/events/command.rs` (499 lines), add `SetShellDir(PathBuf)` next to `SetSandboxRoot`, with a one-line doc. Drop two blank lines there to stay at 500 or under.
- In `shell_prompt.rs`, add `pub(super) fn for_dir(dir: &Path) -> String`. Cache user and host once in a `OnceLock`, and have `detect()` use the same cache.
- In `app/commands/workspace.rs`, handle `SetShellDir` by setting `shell_prompt = shell_prompt::for_dir(&dir)`. Add it to `shows_active_agent_only` in `agent_views/offscreen.rs`.
- Add tests: a unit test for `for_dir`, and an App test where `SetShellDir("/home/n3o/code/zer0")` makes the prompt end with ` zer0]$ `.

### aura-app: one terminal per chat, in the chat's folder

- Add a new module `event_loop/user_terminal/` (`mod.rs` plus `tests.rs`) holding `Terminals`: a `parking_lot::Mutex<HashMap<AgentId, Place>>` where `Place { home, cwd }`. `Place::follow(home)` keeps `cwd` while `home` is unchanged; a new `home` moves the terminal there. `Terminals::dir(agent, home) -> PathBuf` follows and returns the cwd. `Terminals::run(agent, home, line, cols, output) -> Result<Ran, String>` runs `run_user_command` on `spawn_blocking`, falls back to `home` when the remembered cwd is gone, records the new cwd and returns the output, exit code and cwd. The timeout is 30 minutes. The module doc records the behaviour (see Decisions).
- Add `terminals: Arc<Terminals>` to `LoopState` (`event_loop/mod.rs`, plus the test `fixture.rs`). Change `Task::Command` to `{ command, cols, terminals }`, built in `start_work.rs` and passed on in `turns/mod.rs`.
- Rewrite `run_user_command` in `run_command.rs`. It still builds `user_command_proposal` for the tool-use id and args. It streams output through `LiveOutput::new(TerminalCommandOutput, id)`, so `CommandOutput` chunks arrive as now, and runs `terminals.run(agent, &session.kernel.agent_workspace(), …)`. Then it sends `SetShellDir(cwd)` with `send_if_shown`, then `CommandFinished` (adding a `[STOPPED]` line when stopped), and pushes the same tool-use / tool-result pair into the conversation. The result is an `{ok, exit_code, stdout, stderr, cwd}` envelope through `model_content`, so the agent still sees what the user ran. It also records the command line as a chat note. It no longer enqueues anything or calls the kernel. Update the module doc. Add `AgentUi::command_output()` returning a `TerminalCommandOutput`.
- In `send_sandbox_root` (`agents/activate.rs`), also send `SetShellDir(state.terminals.dir(active, &workspace))`, and `/workspace` for a cloud machine. It already runs when an agent or channel is shown (`show_active_agent`, which a new channel's `handle_open` reaches) and after a channel's project change (`reopen_coordinator`). So the prompt is right on open, on create and on a move.
- In `chat_notes.rs` (483 lines), move `OpenConsole` and `StepMoment` into `chat_notes/console.rs`. Add `Note::Command { command }` with a fold and message arm (a `MessageData` with `command: Some(..)`, as the record loader builds) and `pub(crate) fn record_command(agent, command)`. This way a chat rebuilt from the record still lists commands typed after this change. Add a test in `chat_notes/tests.rs`.
- Add tests:
  - `user_terminal/tests.rs`: table tests for `Place::follow`, covering a fresh terminal, a kept `cd` and a moved home.
  - `run_command/tests.rs`: an agent's `run_command {program: "cd"}` (no user source) through `tool_kernel()` and `process_direct` still fails with `binary_allowlist`; and `Terminals::run` with `cd sub` then `pwd` prints `sub`.
  - New `event_loop/tests/channel_terminal.rs`: a channel created in project A sends `SetShellDir(A)` and `pwd` there prints A; `cd` into a subfolder persists for the next `pwd`; moving the channel to B sends `SetShellDir(B)` and the next `pwd` prints B. Paths are compared after `canonicalize`.

## Decisions

- **Folder a terminal opens in**: each chat's terminal belongs to that chat. A channel's terminal is its coordinator's, and opens in the channel's folder: the project's folder, or `<data_dir>/channels/<slug>` without a project. A member's chat opens in its worktree.
- **Folder changes while a terminal is open**: the open terminal moves to the new folder, like an IDE terminal re-rooted with its workspace. Its prompt switches at once when the channel is on screen, its next command runs there, and earlier output stays. A `cd` made in the old folder is dropped.
- **What "real shell" means here**: each line runs in the user's POSIX shell with `-c`, in a pseudo-terminal. The working directory carries over, so `cd` sticks. rc files are not read, because rc files that `exec tmux` and similar would hang it, and exported variables don't carry over to the next line. `git push` works; it is the user's shell.
- **Record**: user commands are no longer written to the agent's kernel record as policy-checked tool calls, since that record is the agents' audit trail. The command line is kept in the chat notes so rebuilt chats show it, and the conversation still gets the call and its output.
- **Not in this change**: the UI still makes the terminal wait while the chat's agent is mid-turn, and earlier commands redraw with the current prompt. These are follow-ups, kept apart from the zui move.

## Checks and shipping

From `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-exec-tools`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-ui`, `cargo test -p aura-app --lib` (`run_command::`, `user_terminal::`, `channel_terminal::`, `chat_notes::`, `agent_lists::`, `queue_edits::`, `channels_projects::`), and `bash scripts/check_file_size.sh`. Add a changelog entry in `repos/aura-harness/changelog.d/<branch>.md`, then run `git_ship`.
