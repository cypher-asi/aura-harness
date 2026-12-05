### Workflows: the right panel has HISTORY and NODE tabs

##### Added

- An open workflow's right panel is now a standard side panel with a tab
  bar: HISTORY, shown when a workflow opens, and NODE. HISTORY lists every
  run, newest first, with its outcome icon, what started it, how long it
  took, and when it started. A click opens the run's details: its outcome,
  start and end times, duration, what started it, its id, and each step
  in order with what it was given and gave and a link to the agent's chat,
  with a button back to the runs. NODE shows the selected node's settings
  and a webhook's URL, secret and buttons.
- Six icons in the icon kit, from Carbon: `Succeeded`, `Failed`,
  `Running`, `Pending`, `Cancelled` and `Back`.

##### Changed

- The panel's run rows, details and buttons are the app's own list rows,
  documents and buttons, so the desktop draws its bar and lists itself
  and the wheel over it scrolls the runs. A NODE tab picked by hand no
  longer jumps back when the pointer moves over the canvas.
