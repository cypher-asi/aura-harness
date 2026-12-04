### Quitting always lets go of the database

##### Fixed

- Closing the app, or Ctrl+C, ends the process within a few seconds
  even when some background work is stuck. Before, the process could
  stay alive with no window, still holding `aura_data/db`, so the next
  `aura` failed with `While lock file: .../db/LOCK: Resource temporarily
  unavailable`, and Ctrl+C or `kill` no longer stopped it.
- A Ctrl+C or stop that comes once the window has already closed ends
  the process at once, instead of waiting for a second one.
