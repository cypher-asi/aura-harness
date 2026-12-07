---
name: Terminal keeps its shell state between commands
overview: Each chat's terminal already carries `cd` between lines (RUS525, landed today). This adds exported variables, keeps each past line's prompt as it was typed, and keeps the terminal's folder across an app restart.
created_at: 2026-12-06T05:29:17Z
author: 53fac3a03300b44f1759a0376c2e85874026de2b251d94f028bc70426b713627
model: claude/claude-opus-5-5
machine: aura-rus598-53fa
todos:
- id: exec-env
  content: 'aura-exec-tools: ShellEnv snapshot via env -0, UserCommand/UserCommandRun env, tests'
  status: pending
- id: ui-prompt
  content: 'UI: ShellRun.prompt, MessageData.command_dir, layout and history use each run''s prompt, tests'
  status: pending
- id: app-terminal
  content: 'aura-app: Place carries env, async dir, cwd kept in terminal.json, notes record the dir, tests'
  status: pending
- id: checks
  content: Changelog entry, fmt, clippy, tests, file-size check
  status: pending
- id: ship
  content: Pull main (RUS582/RUS597 changes), resolve, git_ship
  status: pending
---

# Terminal keeps its shell state between commands

Each chat's terminal already carries `cd` between lines (RUS525, landed today). This adds exported variables, keeps each past line's prompt as it was typed, and keeps the terminal's folder across an app restart.

## Todos

- [ ] aura-exec-tools: ShellEnv snapshot via env -0, UserCommand/UserCommandRun env, tests
- [ ] UI: ShellRun.prompt, MessageData.command_dir, layout and history use each run's prompt, tests
- [ ] aura-app: Place carries env, async dir, cwd kept in terminal.json, notes record the dir, tests
- [ ] Changelog entry, fmt, clippy, tests, file-size check
- [ ] Pull main (RUS582/RUS597 changes), resolve, git_ship

<!-- end of generated header: edit below -->

## How it works today

A line typed in a chat's TERMINAL tab goes `UiEvent::RunCommand` → `event_loop/run_command.rs::run_user_command` → `event_loop/user_terminal::Terminals::run` → `aura_exec_tools::run_user_command` (`exec/aura-exec-tools/src/fs_tools/cmd/user_terminal.rs`). Each line is a fresh `<shell> -c` in a PTY. RUS525's commit `6fd6433ac8`, which landed today, makes the wrapper script write `pwd` to a temp file after the line. `Terminals` then keeps a `Place { home, cwd }` for each agent, so `cd` carries over. The UI's prompt follows `UiCommand::SetShellDir`, which is sent after every line and again when an agent comes on screen (`agents/activate.rs::send_sandbox_root`). Switching to chat and back, or to another member and back, already returns to the same folder.

The user's screenshot most likely predates that commit. Three gaps remain:

- **Exported variables are lost.** Each line is a new process, so `export FOO=1` is gone by the next line, and so is `OLDPWD`, which `cd -` needs.
- **Past lines show the wrong prompt.** Every past command is drawn with the current prompt: `ChatLineCache::set_prompt` clears its cache and `layout.rs` passes `self.prompt` to `shell_lines` for every run. After `cd code`, the line `[n3o@arch-aura ~]$ cd code` is redrawn as `[n3o@arch-aura code]$ cd code`. That doesn't match the screenshot.
- **A restart forgets the folder.** `Terminals` lives only in memory, so after a restart every terminal opens in its home.

## Decisions

- **A state snapshot after each line, not a long-lived shell.** Stopping, timeouts, live output and the agent's copy of the result are all built around one process per line (`run_in_pty`, `ProcessTags`, `stop_commands`). A shell kept open per terminal would need output framed with sentinels, signals sent to the foreground process group, and a respawn after `exit`, all in code the agents' own commands share. Instead, the wrapper already writes the folder after each line, and it will also write the exported environment. The next line starts with exactly that environment. The user gets the same result and every line can still be stopped on its own.
- **What carries over:** the folder; exported variables, including ones the user unset (the next shell starts from a cleared environment plus the snapshot); and `OLDPWD`, so `cd -` works. `SHLVL`, `_` and Aura's own file variables are left out. The display variables (`TERM`, `COLUMNS`, `PAGER`…) are set again for each line, as they are today.
- **What does not carry over:** unexported shell variables, aliases, functions and `set` options. A line that runs `exit`, is stopped or times out never reaches the snapshot, so the terminal keeps its state from before that line. On Windows (`cmd.exe`) only the behaviour from before this change applies.
- **Restart:** the folder survives a restart, the environment does not. `<data_dir>/sessions/<agent>/terminal.json` holds `{home, cwd}` only. Exported variables can hold tokens, so they stay in memory and are never written to disk. If the chat's home has moved, or the saved folder is gone, the terminal opens in its home.
- **The snapshot file is private:** it is created `0600` (`create_new`) before the shell writes to it, and removed when the run ends, like the folder file.
- **Past lines keep their prompt:** each run records the prompt it was typed at. Chat notes also record the folder a command ran in, so a chat rebuilt after a restart draws old lines with their own prompts. Notes written before this change have no folder and use the current prompt, as they do today.
- **Out of scope:** cloud agents' terminals keep their current behaviour. `aura-desktop` paints `aura-ui-terminal`'s frame, so it needs no change of its own.

## Step 1: capture the environment (aura-exec-tools)

- Add `fs_tools/cmd/shell_env.rs` with a public `ShellEnv` (a `BTreeMap<OsString, OsString>`). It is parsed from `env -0` output (NUL-separated `KEY=VALUE`, via `OsStringExt` on unix) with the excluded keys dropped, and applied to a `CommandBuilder` with `env_clear()` followed by each variable. Export it next to `UserCommand` in `cmd/mod.rs`, `fs_tools/mod.rs` and `lib.rs`.
- In `user_terminal.rs`, add `env: Option<ShellEnv>` to `UserCommand` (`None` inherits the app's environment) and to `UserCommandRun` (`None` when no snapshot was written). Add an `AURA_TERMINAL_ENV_FILE` variable. The wrapper script gains `command env -0 >"$AURA_TERMINAL_ENV_FILE" 2>/dev/null` after the `pwd` line. `CwdFile` becomes a pair of state files that are removed on drop, with the env file pre-created `0600`. Apply the snapshot before `display_env`, so the display variables still win.
- Add tests to `cmd/tests/user_terminal.rs`: `export X=1` is reported in `run.env`; feeding that env back prints `1`; `unset` carries over; `exit` reports no env.

## Step 2: keep it per terminal (aura-app)

- `user_terminal/mod.rs`: `Place` gains `env: Option<ShellEnv>`. `follow` resets it when the home moves. `settle` keeps a new snapshot when one came back, and `run` passes `place.env` into the `UserCommand`. `Terminals::dir` becomes `async`, so that it can restore a terminal from disk; add the `.await` at `agents/activate.rs:326`.
- New `user_terminal/kept.rs`: a `KeptPlace { home, cwd }` (serde) under `<data_dir>/sessions/<hex>/terminal.json`, read with `tokio::fs` the first time an agent's terminal is asked for, and written (tmp file plus rename) when its folder changes. Errors only log `warn!`. `Terminals::kept_under(data_dir)` turns this on. `Terminals::default()` stays in memory only, for tests and the fixture. `LoopState::open` (`event_loop/mod.rs:389`) builds it from `lock(&hub.registry).data_dir()`.
- `run_command.rs`: look up the terminal's folder first and pass it to `chat_notes::record_command(agent, command, &dir)`.
- Tests in `user_terminal/tests.rs`: `cd sub && export FOO=bar`, then `pwd; echo "$FOO"` prints `sub` and `bar`; a home move drops both. A second `Terminals::kept_under` on the same folder is back in `sub` and `FOO` is empty; a saved folder that is gone opens home.

## Step 3: each line keeps its prompt (aura-ui, widgets, terminal UI, notes)

- `aura-ui-widgets` `ShellRun` gains `prompt: Option<String>`, the prompt the line was typed at, plus a `Message::shell_at(command, prompt)` constructor.
- `aura-ui-terminal`: `keys/chat.rs::run_terminal_command` uses `Message::shell_at(&command, &self.shell_prompt)`. `renderer/chat_lines/layout.rs` draws `run.prompt.as_deref().unwrap_or(self.prompt)`. `commands/turn.rs::cmd_load_conversation` turns `data.command_dir` into a prompt with `shell_prompt::for_dir`.
- `aura-ui` `MessageData` gains `command_dir: Option<PathBuf>` (`serde(default, skip_serializing_if)`). Fill in `None` in the six full literals (`record_loader/summary.rs`, `api_server.rs`, `handlers/mod.rs`, `handlers/models.rs`).
- `chat_notes`: `Note::Command` gains `dir: Option<PathBuf>` (serde default, so old notes still read), and `FoldedKind::Command` carries it into `command_dir`. `chat_notes/mod.rs` is 480 lines, so if it would pass 500, move the `Folded` code to its own file.
- Tests:
  - An app test in `app/tests/commands_and_shell.rs` follows the screenshot. With `SetShellDir(~)`, run `$cd code`, then `CommandFinished`, `SetShellDir(~/code)` and `Complete`. The prompt ends in ` code]$ ` and the run kept ` ~]$ `.
  - A renderer test in `renderer/tests/terminal_inline.rs` checks that the drawn rows show `~]$ cd code` and then a `code]$ ` prompt.
  - A `chat_notes` test checks that a command's folder comes back in `command_dir`.

## Finish

Write `repos/aura-harness/changelog.d/terminal-remembers-its-directory-between-rus598.md`. Then, from `repos/aura-harness`, run `cargo fmt`, `cargo clippy -p aura-exec-tools -p aura-app -p aura-ui -p aura-ui-widgets -p aura-ui-terminal --all-targets -- -D warnings`, the tests of those crates and `scripts/check_file_size.sh`. Pull main first, because RUS582 and RUS597 are changing `keys/chat.rs`; my change there is one line. Then `git_ship`.
