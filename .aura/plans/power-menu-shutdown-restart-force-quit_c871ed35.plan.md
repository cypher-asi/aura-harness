---
name: 'Power menu: shutdown, restart, force quit'
overview: Add a power button right of the desktop's close X (and /shutdown, /restart, /forcequit in the terminal UI). It opens a menu whose Shutdown and Restart stop all work at a safe point with progress shown, check that aura still builds, then quit or restart. Force quit leaves at once after a confirmation.
created_at: 2026-12-02T20:30:26Z
author: ad1713090d8c0ce86a34c8338694bbfa123bde518210e8f4f0e46402d4401610
model: claude/claude-opus-5-5
machine: aura-rus241-ad17
todos:
- id: icon
  content: Add Icon::Power (Carbon power) to aura-ui icon module, script and NOTICE
  status: pending
- id: events
  content: Add PowerStop/PowerProgress/StopStage/BuildCheck types, UiEvent::PowerStop, UiCommand::PowerProgress
  status: pending
- id: app-power
  content: 'aura-app power module: SourceCheckout, build check, Relaunch, with unit tests'
  status: pending
- id: loop-stop
  content: 'Event loop: LoopEnd, power_stop with progress, quit-token cancel, check, Stopped; background watcher; stop-then-check test'
  status: pending
- id: tui-flow
  content: 'aura-ui-terminal: ModalKind::Power stages, keys/mouse, renderer, slash commands, help, frames exit, tests'
  status: pending
- id: desktop
  content: 'Desktop: power box in tab bar, click opens menu, routing to all tabs, exit effects, run returns Ended, tests'
  status: pending
- id: hosts
  content: 'main.rs and aura-cli runner: force exit and exec relaunch'
  status: pending
- id: docs
  content: docs/power-menu.md and changelog.d entry
  status: pending
- id: verify-ship
  content: fmt, clippy -D warnings, tests, file-size, hakari; git_ship
  status: pending
---

# Power menu: shutdown, restart, force quit

Add a power button right of the desktop's close X (and /shutdown, /restart, /forcequit in the terminal UI). It opens a menu whose Shutdown and Restart stop all work at a safe point with progress shown, check that aura still builds, then quit or restart. Force quit leaves at once after a confirmation.

## Todos

- [ ] Add Icon::Power (Carbon power) to aura-ui icon module, script and NOTICE
- [ ] Add PowerStop/PowerProgress/StopStage/BuildCheck types, UiEvent::PowerStop, UiCommand::PowerProgress
- [ ] aura-app power module: SourceCheckout, build check, Relaunch, with unit tests
- [ ] Event loop: LoopEnd, power_stop with progress, quit-token cancel, check, Stopped; background watcher; stop-then-check test
- [ ] aura-ui-terminal: ModalKind::Power stages, keys/mouse, renderer, slash commands, help, frames exit, tests
- [ ] Desktop: power box in tab bar, click opens menu, routing to all tabs, exit effects, run returns Ended, tests
- [ ] main.rs and aura-cli runner: force exit and exec relaunch
- [ ] docs/power-menu.md and changelog.d entry
- [ ] fmt, clippy -D warnings, tests, file-size, hakari; git_ship

<!-- end of generated header: edit below -->

## How quitting works today

Closing the window (or `/quit`) ends the UI first. Only after that does `SessionTask::finish` (in `aura-app/src/session/mod.rs`) stop background commands and cancel the session's quit token. The event loop then runs `lifecycle::shut_down`: it flushes the saved inbox and queues, cancels every turn and waits 5 s (`SHUTDOWN_GRACE`) for each to record how it ended. The cancel already waits up to 2 s for file writes in flight, so a cancelled turn lands on a safe point. A turn that was under way resumes on the next start (`inbox/saved/resume.rs`), and the merge queue processor recovers an entry cancelled mid-run. All of that is good, but none of it is visible, and nothing checks the build.

The plan reuses that machinery while the window is still open. The loop reports progress to the UI, runs a compile check, and then the UI quits or restarts.

## Shared pieces in aura-ui and aura-app

- `aura-ui`: add `Icon::Power`, Carbon `power`. It goes last in `Icon::ALL` so the existing codepoints stay the same (U+10F018), with `⏻` as the fallback glyph. Also update `scripts/gen_carbon_icons.mjs` and `assets/carbon/NOTICE.md`. RUS234 has been asked; if it adds the icon first, I use its version.
- `aura-ui` events: add a new file `events/power.rs` holding `PowerStop { Shutdown, Restart }`, `PowerProgress { stop, stage }`, `StopStage { Stopping { running }, Checking { command }, Stopped { unfinished, check } }` and `BuildCheck { Skipped, Passed, Failed { command, errors } }`. Add `UiEvent::PowerStop(PowerStop)` and `UiCommand::PowerProgress(PowerProgress)`. `event.rs` and `command.rs` are both at 485 lines, so each gets only a few lines.
- New `aura-app/src/power/` module:
  - `checkout.rs`: `SourceCheckout::current()` decides whether the app runs from an aura source checkout. It finds one when the running executable sits under `<root>/target/<profile>/` and `<root>/Cargo.toml` is the `aura` package. Otherwise it tries `CARGO_MANIFEST_DIR`, which `cargo run` sets. The profile is the name of the executable's folder.
  - `check.rs`: runs `cargo build --bin aura --message-format short --color never`, adding `--release` or `--profile <name>` to match the running build. It runs in the checkout with a 20-minute timeout and `kill_on_drop`. It uses `$CARGO` when set, else `cargo`. The error lines it reports are the `error` lines, at most 40. If there are none, it reports the last 20 lines of stderr.
  - `relaunch.rs`: `Relaunch { exe, args, cwd }` is captured at startup, before the desktop changes into the workspace. A trailing " (deleted)" is stripped from the path. `exec()` uses `CommandExt::exec` on Unix, so the process keeps its pid and the RocksDB lock is never held by two processes. Elsewhere it spawns the new process and the old one exits.
- Event loop:
  - `ui_events/mod.rs`: `PowerStop` takes the same route as `Quit`, but `handle_ui_event` and `run::run_loop` now return how the loop ended (`LoopEnd::Quit` or `LoopEnd::Power(stop)`).
  - New `event_loop/power_stop.rs`, used for `LoopEnd::Power`: flush the saved inbox, cancel the quit token, cancel turns and approvals, and wait up to `POWER_GRACE` (15 s). It sends `Stopping { running }` each time a turn ends. Then it saves the Processes tab, closes the traces, sends `Checking`, runs the check (skipped when no checkout is found) and sends `Stopped`. Cancelling the quit token stops the merge queues, factory scans and local git right away. The check is passed in as a closure so tests can replace it.
  - `lifecycle::shut_down` becomes a thin wrapper around `shut_down_within(grace, report)`.
- `session/mod.rs`: `launch` spawns a small watcher that stops background commands once the quit token is cancelled, whoever cancels it. A cargo build should not start while an agent's `cargo test` holds the build lock.

## The flow in the terminal UI App

A new `app/power/` module adds `ModalKind::Power`. It stands above approvals and dialogs and moves through these stages:

- **Menu**: the standard `components::menu` (`place_menu`, `render_menu`, `row_at`, `step`), anchored at the top-right cell, with "Shut down", "Restart" and "Force quit…".
- **ConfirmForceQuit**: `y` or Enter quits now; `n` or Esc goes back.
- **Stopping**: shows the steps (stop work: N turns still ending, check the build: command, then quit or restart), plus `f` to force quit, which asks for confirmation first.
- **CheckFailed**: an attention-toned dialog that shows the command and its error lines. `q` quits anyway (for Restart, "Quit without restarting"). `c` cancels: since work is already stopped and saved, Cancel reopens aura on the build it is running now. That build is unchanged, because cargo replaces the binary only after a successful build, and the reopened app resumes the stopped work.

`App::power_exit()` returns `Quit`, `Relaunch` or `Force`.

- When the check passes or is skipped, Shutdown sets `Quit` and Restart sets `Relaunch`.
- `UiCommand::PowerProgress` puts any App into the Stopping stage. The desktop sends it to every tab, so every tab shows the same dialog.
- `App::session_gone()` counts a closed command channel as stopped with no check; this covers the desktop demo session.
- Slash commands `/shutdown`, `/restart` and `/forcequit` are added to the slash menu and to help. The terminal has no window-controls spot, so these commands are its version of the menu.
- `terminal/frames.rs` ends the frame loop once a power exit is set.
- `renderer/modals/power.rs` draws each stage.

## Desktop wiring

- `tab_bar.rs`: `Hit::Power` becomes the fourth box in `CONTROLS`, right of Close. `tab_bar/quads.rs` draws `Icon::Power` with `shapes::icon::icon_in`, using the same hover fill and ink as the other boxes.
- `shell/pointer/press.rs`: a left click on the power box opens the front tab's power menu.
- `Shell`: after commands, input and ticks, it looks for a power exit in any tab and pushes `Effect::Exit`. `Shell::session_ended` tells the tabs. `router/routing.rs` sends `PowerProgress` to all tabs. In `demo.rs`, `Quit | PowerStop` ends the demo; that is a one-line change because the file is at 499 lines.
- `shell::run` and `aura_desktop::run` return how the window ended.
  - For `Force`, `run` exits the process right after the window closes, skipping `finish` and the runtime teardown.
  - For `Relaunch`, `src/main.rs` calls `relaunch.exec()`.
- `aura-cli/src/runner.rs` (`run_terminal`) does the same for the terminal: force quit restores the screen and then exits; Relaunch runs the normal teardown and then `exec`.

```mermaid
flowchart LR
  A[Power menu] -->|Shut down / Restart| B[UiEvent::PowerStop]
  B --> C[Loop: flush queues, cancel token, cancel turns, wait up to 15 s]
  C --> D[Save processes, close traces]
  D --> E{Source checkout?}
  E -->|no| G[Stopped: Skipped]
  E -->|yes| F[cargo build --bin aura]
  F --> G2[Stopped: Passed / Failed]
  G --> H[Quit or exec new binary]
  G2 -->|passed| H
  G2 -->|failed| I[Dialog: quit anyway / cancel = reopen running build]
  A -->|Force quit, confirmed| J[process exit now]
```

## Tests

- `aura-app` `power` unit tests:
  - Checkout detection with a tempdir tree.
  - The cargo arguments for each profile.
  - Error-line extraction.
  - A run with a fake program: a `sh` script that passes, fails and times out.
  - The relaunch command's program, args and cwd.
- `aura-app` event loop test (the stop-then-check flow), using the fixture with a slow turn running. It runs the power stop with a fake check that records whether the turn had already ended and its session had been saved. It asserts that the commands arrive as `Stopping { running: 1 }`, then `Checking`, then `Stopped`, in that order.
- `aura-app` session test: cancelling the quit token stops background commands.
- `aura-ui-terminal` App tests:
  - Menu keys and clicks.
  - Force quit confirmation, yes and no.
  - Progress moves the stages forward.
  - Passed gives `Quit` (Shutdown) or `Relaunch` (Restart); Skipped behaves like Passed.
  - Failed shows the errors; `q` and `c` give their exits.
  - The slash commands.
  - `session_gone`.
- `aura-desktop` tests:
  - The power box hit-tests right of Close.
  - A click opens the menu in the front tab.
  - A power exit in any tab pushes `Effect::Exit`.
- Checks before shipping: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test` for aura-ui, aura-ui-terminal, aura-app, aura-desktop and aura-cli, `scripts/check_file_size.sh`, and hakari (no new dependencies are expected).

## Docs and coordination

- New `docs/power-menu.md` covers what each option does, the 15 s grace, the check command and how the profile is chosen, the 20-minute timeout, skipping the check outside a checkout, Cancel reopening the running build, restart by `exec` (spawn outside Unix), and a cargo build left running if you force quit during the check.
- Changelog entry: `changelog.d/power-menu-shutdown-restart-force-quit-rus241.md`.
- RUS237, RUS234 and RUS236 have been asked about overlap. I stay out of `context_menu/` and `components::menu`, using the menu component only through its public functions. If one of them lands on the tab bar or the icon module first, I rebase onto their change.
