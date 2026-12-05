### A member's card shows its model, tokens, cost, session time, repo and branch

##### Added

- The card of a channel member in MEMBERS, opened by hovering its code, ends with what its session used and where it works: the models its calls went to, its input and output tokens, its cache reads and writes, its cost, how long its session has run, and its repo and branch. Tokens and dollars read as the status line and `/cost` write them. Before the member makes a model call it says `No model calls yet`; a cost with no price reads `Not priced`; with no repo or branch known it says `No repo or branch`. The terminal and the desktop show the same card.
- `SessionTotals` carries when the session started (`started_ms`), and the app sends a session's totals after each local turn, on a new session or a fresh task, and for every channel member at rest at startup (`Checkpoints::load_current_at_rest`, which replaces `load_current_todos`).
- `aura_ui::format::format_duration` (`45s`, `3m 05s`, `2h 10m`), which the canvas's durations use too.

##### Fixed

- After `/new` or a task that starts fresh, the agent's `/cost` and status line show the new session's usage instead of keeping the last one's. Re-syncing the same session's totals no longer clears its count of compactions.
