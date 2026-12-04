### Programmed agents in the AGENTS tab

##### Added

- AGENTS lists the running instances of the programmed agents
  (`merge-runner`, `supervisor`) under their definitions, which show a
  settings icon instead of `@`: a status dot (running, idle, stuck in red,
  stopped), what each serves and does, and its code (`MRU1`, `SUP1`), in
  the terminal and the desktop app.
- Clicking an instance opens it: a merge runner its runner panel, the
  supervisor a panel with its state, place, start, recent restarts and log.
  Its menu has Open, and Stop while it may be stopped. The supervisor's
  MEMBERS row opens the same panel. See `docs/programmed-agents.md`.
