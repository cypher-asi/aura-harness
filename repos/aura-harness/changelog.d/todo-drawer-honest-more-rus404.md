### The to-do drawer counts every row it hides

##### Fixed

- The TO-DO drawer under the chat no longer hides active rows without
  saying so. Its `+N more` now counts every active row left out,
  merge-queue landing rows included, and keeps counting the open rows
  scrolled above an opened "Finished to-dos" list. So the rows on screen
  and `N` always add up to the header's `N active`. Before, a landing
  row or an opened history could push to-dos out of view while the hint
  went away, so "6 active" showed 2 rows.
- When the drawer is short of room, the to-dos waiting on you show right
  after the one in progress and the "Finished to-dos" row, ahead of
  pending to-dos and landing merges, instead of being the ones dropped.
- A click on `+N more` (or Alt+M) now opens the drawer at the first row
  it counted, so the hidden rows come into view, even when the only
  hidden rows are merges.
