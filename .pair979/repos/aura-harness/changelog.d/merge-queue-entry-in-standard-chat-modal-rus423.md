### Merge queue entry details in the standard dialog

##### Changed

- A QUEUE entry's details (`MERGE Q1073`: its state, branch, agent,
  entry, times, runner, head, waits, `Open branch`/`Open PR` and
  `Live run`) open in the app's standard dialog, the model picker's box,
  in the terminal and on the desktop, instead of a wider box of their
  own. They are centred at the standard width with a close button, and
  Esc, the button or a click off the box close them, as they close the
  other dialogs. Long values wrap, so nothing is cut and every fact and
  action stays.
