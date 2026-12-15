### A cloud turn picked up after Aura reopens reconnects once and streams live

##### Fixed

- Reopening Aura while a cloud member is mid-turn shows one "Reconnecting…" row that ends once Aura has caught up. Before, it showed two "Reconnected; its turn runs on." rows, the first one unfinished.
- Once caught up, the turn's chat shows everything its machine did while Aura was closed, then streams the step under way and the rest live, as a turn asked from here does. Before, it changed only when the machine finished a step, so a long build, subagent or model call sat on "Thinking…" with nothing under it. A turn whose stream drops mid-turn also streams again once it reattaches. This needs a node from this build; an older node is followed as before.
- Taking a cloud member back up after a reopen is now one sequence with one owner per member: locate its machine, claim it once, copy its record up to date, then decide once whether its turn still runs (follow it live) or ended (settle it and start its queued work). No second follow can start for the same member while its claim runs, and no other copy of its record races the follow's, so the chat hears of every entry copied. The sequence and its invariants are written down in `hub/reopen.rs`.
