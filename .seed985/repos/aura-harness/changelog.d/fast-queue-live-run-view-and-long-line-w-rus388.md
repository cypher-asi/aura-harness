### A merge's live run view is fast, and its long lines wrap under their text

##### Fixed

- Opening a merge from QUEUE and following its run no longer stalls: on
  a run of 5,000 lines every frame (opening, scrolling, new output,
  expanding) took about half a second, and now takes under 2 ms at
  20,000 lines (`docs/performance.md`, "Merge queue live run view").
  Lines are split and cleaned once as they arrive, each line's wrapped
  rows are counted once and kept, and only the rows on screen are laid
  out.
- Opening a merge's panel again no longer adds its whole log a second
  time: the first part of each watch replaces what the UI held.
- Long output lines wrap at words and after `/`, `\` and `::` instead
  of mid-word, and each row after the first starts under the line's
  text instead of at column 0, in the merge panel and the merge runner
  panel. The `N-M/total` counter still counts lines.

##### Changed

- A merge shown over the chat follows its run's output once scrolled to
  its bottom; scrolled up, its footer says `N more below, End follows`.
- The UI holds a run's newest 20,000 lines of output, up from 5,000. The
  merge runner panel still shows a running run's newest 5,000.
