### The merge history's warning test keeps its warning under load

##### Fixed

- `history::tests::a_mismatch_is_warned_about_and_the_history_kept` still
  missed its warning now and then in a loaded `cargo test --workspace`.
  While its scoped subscriber was the only one registered, `tracing` took
  a callsite's interest from the thread that asked, so a test thread with
  no subscriber that hit the same `warn!` first still cached it as never
  enabled. The test now keeps warnings with one global subscriber, which
  answers for every thread and keeps those of the thread being tested.
  `a_warning_is_kept_when_another_thread_hit_its_warn_first` hits the
  `warn!` on another thread first, which lost the warning every time
  before.
