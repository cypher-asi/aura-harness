### The GRAPH canvas's status marks look the same on every machine

##### Fixed

- A card's `✓`, `✗` and `●` on the GRAPH canvas are now drawn as the
  window's own shapes, the same ones the terminal grid uses. Before,
  they were written in Geist Mono, which has no `✓` or `✗`, so the `✓`
  came from whichever system font had it and was a different size on
  each machine. That made the `graph_pinned` test fail on the user's
  computer, where the merge queue now runs, while it passed on GitHub's
  runners. The test's pinned hash is re-taken for the new marks.
