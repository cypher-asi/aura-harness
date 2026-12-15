# Power menu: shut down, restart, force quit

The desktop app has a power box at the right end of its title bar, right
of the close box. It opens a menu of three choices. The terminal UI has
no window controls, so it offers the same choices as the commands
`/shutdown`, `/restart` and `/forcequit`.

The power menu is for people working on aura itself. After a shutdown or
a restart the app starts again without anyone fixing a broken build
first, because the build was checked before the app quit.

## Shut down

1. The event loop stops taking events. The saved inbox and queues are
   written to disk, as on any quit, so the next start resumes them.
2. The session's quit token is cancelled. The merge queues, factory scans
   and local git stop, each at its own safe point; a merge cut short is
   recovered by the next processor. The agents' background commands
   (an agent's `cargo test`, say) are killed, so none holds Cargo's lock
   during the check.
3. Every running turn is cancelled and given **5 s** (`POWER_GRACE`) to
   end. The commands its tool calls are running in the foreground are
   killed. A cancel lets file writes already under way finish (up to 2 s)
   and pairs every tool call with a result, so each turn saves a whole
   session. A turn cut short resumes on the next start. The dialog shows
   how many turns are still ending.
4. At the same time, the Processes tab is saved and the run traces are
   closed (within 1.5 s, `SAVE_GRACE`), and the build is checked (see
   below), with the dialog showing the command. The saved inbox's write,
   started in step 1, is waited for.
5. The dialog shows that the stop is over.
6. If the check passes, or there was nothing to check, the app quits. If
   it fails, the dialog shows the command and its error lines and asks:
   - **Quit anyway** (`q`): quit as is.
   - **Cancel** (`c` or Esc): reopen aura. The work is stopped and saved
     by then and can't be started again in the same session, so Cancel
     starts the app again on the build it is running now. A failed build
     leaves that binary untouched, because Cargo replaces it only after
     a successful build. The stopped work resumes in the reopened app.

`f` in the progress dialog force quits, after asking.

## Restart

The same stop and check, then the app starts again from the freshly
built binary. If the check fails, it does not restart into the broken
build: the dialog offers **Quit without restarting** or **Cancel**, as
above.

The app starts again with the same executable path, arguments and
starting folder. These are captured when the app starts, before the
desktop moves into its workspace. On Unix it replaces the running
process (`exec`) and keeps its pid, so two apps never hold the data
directory's locks at once; every file Rust opens is closed on `exec`. On
other systems it starts the new app and then exits, and the new app may
briefly find the old one's lock still held. That path is untested.

## Force quit

Force quit asks first (`y` or Enter to quit, `n` or Esc to go back), then
exits the process at once. Nothing is stopped or checked. Turns are cut
off wherever they are, and they resume from their last checkpoint on the
next start. A build check under way when you force quit keeps running on
its own until it ends.

## The build check

```
cargo build --bin aura [--release | --profile <name>] --target-dir <target> --message-format short --color never
```

- It runs in the aura checkout. It uses `$CARGO` when that is set, else
  `cargo`.
- The profile and target directory are those of the running binary: its
  folder's name (`debug`, `release` or a custom profile) and the folder
  above. So the check rebuilds the exact file a restart starts.
- It builds with the default features. A binary built with other
  features is rebuilt with the defaults.
- A check that runs longer than **20 minutes** is killed and counts as
  failed.
- The errors shown are the output's `error` lines (at most 40, and 12 in
  the dialog). If there are none, the last 20 lines are shown.

### When the check is skipped

The app counts as running from an aura source checkout only when its
executable is in a Cargo target directory: the folder above the
executable's folder holds Cargo's `CACHEDIR.TAG`. The checkout must also
be found, as the first folder above the executable whose `Cargo.toml` is
the `aura` package, else at `AURA_SOURCE_DIR`, else at
`CARGO_MANIFEST_DIR` (which `cargo run` sets). Set `AURA_SOURCE_DIR`
when the target directory is outside the checkout.

An installed binary, or one in a target directory with no aura checkout
found, skips the check: Shut down quits and Restart restarts as soon as
work has stopped. Target directories with a target triple in them
(`target/<triple>/debug`) are not recognized, so their check is skipped
too.

## Where it lives

- `aura-ui`: `Icon::Power` (Carbon `power`), and `events/power.rs`,
  which holds `UiEvent::PowerStop` and `UiCommand::PowerProgress`.
- `aura-app`: `power/` holds the checkout detection, the check and the
  relaunch. `event_loop/power_stop.rs` holds the stop.
- `aura-ui-terminal`: `app/power/` holds the menu and dialogs, as
  `ModalKind::Power`, and `renderer/modals/power.rs` draws them.
  `App::power_exit` tells the host how to end.
- `aura-desktop`: the power box in `tab_bar.rs`. `Shell` closes the
  window once any tab's power exit is set, and `aura_desktop::run`
  restarts or force quits.
- `aura-cli`: `run_terminal` does the same for the terminal.
