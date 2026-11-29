### "+N more" in the to-do drawer loads more to-dos

##### Added

- Clicking "+N more" under the to-dos above the chat's input, or
  pressing Alt+M, now loads the next 20 to-dos into the drawer. It used
  to do nothing. The drawer then scrolls with the wheel or Alt+PgUp and
  Alt+PgDn, stays at most twenty rows tall, and keeps "+N more" after
  the last one loaded until all are in. Loaded to-dos look the same,
  and clicking one still opens its agent. Folding the drawer, switching
  to another agent, or a list short enough again brings back the usual
  view.
- A maximize button (⤢) next to the to-do drawer's "—" grows the
  drawer to the full height of the chat, the input still below it, and
  loads the rest of the to-dos as you scroll to them. Click it again
  (⤡) or press Esc to put the drawer back. Folding it while maximized
  folds it; opening it again maximizes it again.

##### Fixed

- Scrolling a long to-do list no longer makes the drawer's top edge jump,
  and the scroll no longer slips to the chat above it for a moment. The
  drawer keeps its height while you scroll, and a burst of scrolling
  stays with the panel it started in until you pause.
