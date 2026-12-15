### The merge queue tests four entries at a time

##### Changed

- This repo's merge queue tests up to four waiting entries as one merge
  (`batch = 4` in `.aura/merge-queue.toml`) and lands them together at
  exactly the commit it tested, instead of one at a time at 4 to 5
  minutes each. A failing batch lands nothing and costs no entry an
  attempt: it is halved until the entry that breaks it fails on its own,
  with its own report to its agent, and the entries around it land. It
  takes effect once this lands on main, with no restart; `batch = 1`
  turns it off the same way. See `docs/merge-queue-runner.md` §7.
- A test covers a failing entry at the front of a batch: the entries
  behind it land, and main never holds it.
