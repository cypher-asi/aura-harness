### More room between list items in the desktop window

##### Changed

- Every list item in aura-desktop is now half a grid row taller than
  its rows: single-line rows (CHANNELS, PROJECTS, AGENTS, ARCHIVE,
  INTEGRATIONS, the side and Kernel panels' lists) are 1.5 rows tall
  instead of 1.3, and two-line items (a channel's MEMBERS and HISTORY,
  BENCH) 2.5 rows, so every two items sit the same distance apart.
  Clicks, hover and drags land on the row drawn under the pointer, and
  menus over a list stay their normal size. One setting,
  `LIST_ITEM_GAP_EM`, tunes it.
- The terminal keeps one cell per row: any spacer row would cost a third
  to a half of what a list shows.
