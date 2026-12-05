### AGENTS drops routine runner and desktop-app status from its rows

##### Changed

- A merge runner's row in AGENTS no longer says `Ready on <machine>` or
  `Starting its cloud runner`. Its dot and cloud already show how it
  stands. Merges under test, holds, what waits, landing, sleep, this
  computer and every error are still said.
- The supervisor's `desktop app` row no longer says `Watching the app`
  or `Watching; started the app again ...` while it watches. `Stale` and
  `Dead` are still said.
- MEMBERS rows and each instance's RECENT keep the full text; the
  instance panel's `Now` line is left out while there is nothing more to
  say.
