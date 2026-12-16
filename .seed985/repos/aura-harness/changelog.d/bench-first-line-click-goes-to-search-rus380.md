### Tests

- BENCH: tests now cover a click on the first line of a benchmark, the one
  right under the search row. On the desktop, a press on every few pixels
  of that line, at 1x, 1.25x, 1.5x and 2x, shows the benchmark. The test
  also checks that the line's glyphs are painted where the pointer finds
  it, and that the search row still takes its own clicks. The terminal
  gets the same check, at its own pitch and at the desktop's. The
  first-line misroute reported while adding fold animations does not
  reproduce on main: the search row's hit-test gives way to list rows.
  The benchmark fold-motion test clicks the first line again.
