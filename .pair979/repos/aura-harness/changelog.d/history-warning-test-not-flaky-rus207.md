### The merge history's warning test is no longer flaky

##### Fixed

- `history::tests::a_mismatch_is_warned_about_and_the_history_kept` could
  miss its warning when another test thread hit the same `warn!` first
  with no subscriber, caching the callsite as never enabled. The test's
  subscriber now asks to be consulted on every event and rebuilds the
  interest cache once it is in place.
