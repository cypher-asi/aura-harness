### The merge queue cuts off a silent check and shows cargo test live

##### Changed

- A merge queue build or test that prints nothing for
  `check_silence_secs` (default 10 minutes, a new key in
  `.aura/merge-queue.toml`) is cut off as a timeout: a batch is halved
  until the silent entry runs alone and the others land, and an entry
  alone fails once, saying `check printed nothing for 10 min`. This repo
  also lowers `check_timeout_secs` to 40 minutes.

##### Fixed

- The queue's live feed reads a plain `cargo test` run (a runner
  without cargo-nextest): the binary under test and the tests run so far
  as its status, each failing test, a test running past 60 s and a
  failed `test result:` as lines. Such a run said nothing for its whole
  test step before, and was flagged stuck while it worked.
