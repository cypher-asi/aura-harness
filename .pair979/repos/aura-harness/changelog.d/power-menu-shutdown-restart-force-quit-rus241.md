### Power menu: shut down, restart, force quit

##### Added

- A power box right of the desktop app's close box opens a menu with
  Shut down, Restart and Force quit; the terminal UI has `/shutdown`,
  `/restart` and `/forcequit`.
- Shut down and Restart stop all work at a safe point while a dialog
  shows it: queues saved, merge queues and background commands stopped,
  turns cancelled and given 15 s to save. Then they check that aura
  still builds (`cargo build --bin aura` in the running profile, skipped
  outside a source checkout) before quitting or restarting from the
  freshly built binary. A failed check shows its errors and offers quit
  anyway, or cancel, which reopens the build that is running.
- Force quit asks, then leaves at once without stopping anything.
- `Icon::Power` (Carbon `power`). See `docs/power-menu.md`.
