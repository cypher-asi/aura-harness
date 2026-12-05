### The power menu no longer hides a channel's tabs

##### Fixed

- Opening the power menu from the desktop window's power box no longer
  makes the right panel's tabs vanish until it closes: an open channel's
  MEMBERS, QUEUE, TASKS, INFO and HISTORY stay in place under the menu.
- Cause: the power menu was drawn straight into the cell grid, below the
  window's top-right corner, over the right column's title bar. The
  desktop draws a panel's title bar only where the grid left the bar's
  cells untouched (so a dialog's backdrop hides them), and dropped the
  whole bar the menu's border crossed.
- Now the power menu is a popup like the right-click menu (`Overlay` in
  `aura-ui-terminal`): the desktop keeps the bars of the frame without it
  and paints the menu over them. The stop and build-check dialogs that
  follow it are still modals.
