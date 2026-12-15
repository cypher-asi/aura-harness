### A swarm journal shows how a night's run went

##### Added

- `~/.aura/logs/swarm.jsonl` records what the swarm did, one JSON line
  per event: each agent's and coordinator's turns (what started them,
  how they ended, how long they ran), the notices and inbox messages
  delivered, the merge queues' entries, holds and changes made by hand,
  and each cloud runner's state changes with the error behind them.
  Every minute a heartbeat records each member's state, what each
  queue holds and how long its oldest entry has waited, and how busy
  the event loop is. `scripts/swarm_timeline.py` summarizes it, and
  `docs/swarm-journal.md` describes the records.
- A watchdog thread writes a `stall` record when the app stops moving
  for a minute, with what each thread waits on, so a frozen night shows
  where it froze.

##### Fixed

- The desktop app no longer freezes when the terminal it was started
  from stops reading its log output: log lines to the terminal are
  dropped (and counted) rather than blocking the app.
