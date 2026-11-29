### BENCH lists each benchmark on two rows, like a channel's MEMBERS

##### Changed

- Each BENCH item now takes two rows. The first shows the benchmark's
  state as the shared status dot (queued, running, passed, failed or
  stopped), what it ran, a fold arrow when it has agents, and its number
  at the right. The second, muted, says what it compares, its result
  (`A 3–1 B`, `checks 7/10` or `4/10 runs`) and when it started, as
  `2 h ago`. Its arms, runs and their agents unfold on two rows too,
  with each run's check, cost and time.
- The whole item is one row of the list: a click or the pointer on
  either of its rows picks it, the keys move an item at a time, and the
  wheel scrolls items without moving the highlight.
