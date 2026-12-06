---
name: 'Channel terminal: whole-app pwd test'
overview: Add an aura-app integration test that starts a real session on temp folders and drives the channel terminal through UI events, checking that `pwd` follows the channel's folder, `cd` sticks, a project change moves the terminal and drops the old `cd`, and a channel with no project opens in its channel folder.
created_at: 2026-12-06T02:05:34Z
author: e9a165026f28d852fbf41410a50f774c6103f7ba398571d10f0034033314e628
model: claude/claude-opus-5-5
machine: aura-rus537-e9a1
todos:
- id: base
  content: Start the task branch; merge RUS525's branch in unless it has landed on main
  status: pending
- id: test
  content: Write tests/it/channel_terminal.rs (TestHome, App driver, two scenarios) and register it in tests/it/main.rs
  status: pending
- id: run
  content: Run the test; fix any terminal bug it finds with a unit test beside the fix
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings on aura-app and the file-size check
  status: pending
- id: ship
  content: Add the changelog fragment and git_ship
  status: pending
---

# Channel terminal: whole-app pwd test

Add an aura-app integration test that starts a real session on temp folders and drives the channel terminal through UI events, checking that `pwd` follows the channel's folder, `cd` sticks, a project change moves the terminal and drops the old `cd`, and a channel with no project opens in its channel folder.

## Todos

- [ ] Start the task branch; merge RUS525's branch in unless it has landed on main
- [ ] Write tests/it/channel_terminal.rs (TestHome, App driver, two scenarios) and register it in tests/it/main.rs
- [ ] Run the test; fix any terminal bug it finds with a unit test beside the fix
- [ ] Run fmt, clippy -D warnings on aura-app and the file-size check
- [ ] Add the changelog fragment and git_ship

<!-- end of generated header: edit below -->

## Where this sits

RUS525's branch `aura/channel-terminal-user-shell-rus525` adds `event_loop/user_terminal` (a `Terminals` map that keeps each chat's folder and follows the chat's home) and rewires `run_command.rs`, so a typed line runs in the user's shell in `session.kernel.agent_workspace()`. It has not landed on `origin/main` yet. When the build starts I'll check again (`git merge-base --is-ancestor`). If it has landed, I'll build on main. If not, I'll merge `origin/aura/channel-terminal-user-shell-rus525` into my branch so the test runs against that code, and the queue will apply only my file once theirs lands.

Nothing drives the whole app for this yet. The closest example is `crates/surface/aura-app/tests/it/shutdown_perf.rs`. It calls `aura_app::session::start` with the `mock` provider and a temp data dir, sends `UiEvent`s and reads `UiCommand`s, and that is the path this test takes.

## The test: `tests/it/channel_terminal.rs`

This is a new module in aura-app's single integration-test binary, with `mod channel_terminal;` added to `tests/it/main.rs`. It is `#![cfg(unix)]` because it runs `pwd`, `cd` and a POSIX shell, and it allows unwrap/expect as the other `it` files do. It has one `#[test]` so there is only one session per process: the factory service and chat notes are process-global, so two sessions in parallel could interfere. Each scenario is its own named async step, which keeps every function under 50 lines.

**Isolation.** A `TestHome` guard holds tempdirs and sets three variables before the runtime is built: `HOME`, `AURA_HOME` (`<home>/.aura`) and `AURA_STATE_KEY_FILE` (a path in a tempdir, which the store creates on first start). Without them the session would write run traces to the developer's real `~/.aura` and a store key to their OS keychain. `shutdown_perf` sets the same variables; the only other test in this binary that runs by default (`highlight_priority`) doesn't read the environment. The runtime is `aura_app::threads::Budget::of_machine().runtime()`, stopped with `stop_runtime`, as in `shutdown_perf`.

**Driver.** A small `App` wraps `UiSession` and provides:
- `send(event)`.
- `wait_for(what, pick)`: reads commands until `pick` matches, with a 60 s timeout on each `recv`. It never sleeps. It fails fast with the message when the session sends `ShowError`, either top-level or inside `ForAgent`, so a refused create or update shows up as the failure instead of a timeout.
- `open_project(folder)`: sends `UiEvent::CreateProject { switch: false }` and returns `ProjectOpened.project_id`.
- `create_channel(slug, project_id)`: sends `UiEvent::CreateChannel` (local placement, no target branch) and returns the `ChannelSummary` for that slug from `SetChannels`, which gives `id` and `coordinator_id`.
- `run(agent, line)`: sends `UiEvent::RunCommand { cols: 120 }`, waits for `ForAgent { CommandFinished }` for that agent, and asserts there is no exit code.
- `pwd(agent)`: runs `pwd` and returns the trimmed, canonicalized output.
- `wait_idle(channel_id, coordinator)`: waits for a `SetChannels` where the coordinator's member row has `running == false`. `UiCommand::Complete` goes out before the loop handles the turn's `WorkDone`, so without this wait an `UpdateChannel` sent right after a command can hit `CoordinatorBusy`. The agent lists are paced, but the last request is always sent, so this wait always ends.
- `change_project(channel, project_id)`: sends `UiEvent::UpdateChannel` with the same title, description and placement, and waits for `SetChannels` to show the new `project.id`.
- `finish()`: drops `events` and `commands`, then awaits `task.finish()`.

All paths are compared after `canonicalize()`, so temp folders behind symlinks (macOS `/var`) still match.

**Scenario 1: a channel with a project.**
1. Open project A, a tempdir with a `src` subfolder.
2. Create channel `term-project` on A. `pwd` should print A.
3. Run `cd src`, then `pwd`; it should print A/src, which shows `cd` carries over.
4. Open project B, wait until the coordinator is idle, and change the channel's project to B.
5. `pwd` should print B, not B/src or A/src.

**Scenario 2: a channel with no project.** Create channel `term-solo` with no project. `pwd` should print `<data_dir>/channels/term-solo`, using `UiSession::data_dir`. The `channels` segment is the layout documented on `create_channel`.

## If the test finds a bug

If a step fails on the code under test, for example a coordinator whose `agent_workspace()` isn't its project or channel folder, or a terminal that keeps the old folder after the move, I'll fix it in `aura-app` in this same entry. I'll add a focused unit test beside the fix and describe the bug in the report and changelog. If startup sends a harmless `ShowError` in a sandbox (for example, no sign-in), I'll narrow the fail-fast check to errors after the scenario starts instead of skipping errors in general.

## Shipping

The changelog fragment is `repos/aura-harness/changelog.d/<branch last part>.md`, under an `##### Added` heading, unless a fix makes it `Fixed`. Checks, run from `repos/aura-harness`:
- `cargo test -p aura-app --test it channel_terminal::`
- `cargo fmt --all -- --check`
- `cargo clippy -p aura-app --all-targets -- -D warnings`
- `bash scripts/check_file_size.sh`

Then `git_ship`.
