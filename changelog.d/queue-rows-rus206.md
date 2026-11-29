### A channel's QUEUE lists each merge on four rows, like MEMBERS

##### Changed

- Each merge on a channel's QUEUE tab is now one list item of four rows.
  The first shows its state as the shared status dot (queued, testing,
  landed, failed, or a hollow dot when parked or superseded), its title
  (the branch's last segment) and, at the right, the code of the agent
  that pushed it, which opens that agent when clicked. Under it, muted:
  the branch (a GitHub link), the state with its timing (`testing in
  batch of 3 · 2 min`, `failed 5 minutes ago · attempt 2`), and why it
  stopped or its PR (`PR #12 · on GitHub · overlaps 2`).
- The pointer and the highlight fill an entry's four rows. ↑↓, PgUp/PgDn
  and Home/End move by entry; the wheel scrolls without moving the
  highlight. Enter, or a click on an entry, opens its full detail (the
  failing tests and their output, every time and fact, its actions),
  and Esc or `← QUEUE` goes back.
- An entry's actions show as links on its first row while it is lit, and
  run from the keys on the highlighted entry: `r` requeues a failed
  merge, `p` prioritizes a waiting one, `x` cancels a waiting one and `u`
  unparks a parked one. A key does nothing on an entry without that
  action. The hold (`Held by …: why` with its Resume link, or `Hold the
  queue`) stays a line of its own above the list.
- The session now sends when a merge last started, so a running merge
  counts its time from then.
- In the desktop app each QUEUE entry gets the same half row of room as
  every other list item.
