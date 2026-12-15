### The QUEUE clear-history test no longer fails in a busy test run

##### Fixed

- `test_clearing_the_history_asks_first_and_sends_one_action_on_y` now
  passes every time. Clicking the clear button and pressing `n` post two
  notices, and a notice raises the side panel's bottom border over the
  docked `Merges into main` row on the real clock. In a busy parallel
  `cargo test -p aura-ui-terminal` run, the border could cover that row
  by the next frame, so the second click could not find the button. The
  test now checks both notices, lets 50 ms pass on the notice's clock on
  every run, and clears the notices before it clicks again.
