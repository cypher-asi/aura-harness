### The merge queue copes with pushes to main it didn't make

##### Fixed

- A push straight to main that holds waiting entries' code no longer
  stalls the queue. Right after each batch's fetch, an entry whose
  commits are on main already, or whose PR was merged on GitHub (the
  merge button, a squash or a rebase), is recorded merged "outside the
  queue", and one whose branch was deleted unmerged is removed with a
  reason that says to push it again. Their owners are told as for any
  finished entry, and the rest are batched again at once, at the same
  size. Before, every batch holding such a "ghost" failed before any
  test ran and the queue landed one entry per run.
- A branch missing from the remote drops only its own entry from a
  batch's fetch, never the whole batch.
- Main moving while a run is checked is nobody's fault: the run is
  tested again on the new main, and when main keeps moving its entries
  go back uncharged and run again as a batch, instead of dropping to one
  at a time or failing a lone entry with "kept moving". The landing
  lease is kept throughout. After three such runs in a row the queue
  falls back to what it did before, so it can't loop for good.
- The run record names these runs with the cause `outside`.

The cloud runner picks this up once it runs a build with it: the app
upgrades its runner to its own build, so update the app, or recycle the
runner. See `docs/merge-queue-runner.md` §10, "Pushes from outside the
queue".
