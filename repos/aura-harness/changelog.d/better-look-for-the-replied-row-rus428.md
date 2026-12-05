### A message from another agent reads as part of the chat

##### Changed

- A reply, assignment or message another agent sent through the inbox
  no longer shows as one gray monospace line led by `✉` and cut off
  with `…`. Its row now leads with the fold chevron, sets the sender's
  code apart as an identifier (`ENG19`), says what it is in muted gray
  (`replied`, `assigned` or `wrote`) and gives the subject in the chat's
  text color, wrapped over as many lines as it takes instead of being
  cut short. The desktop draws it in the chat's own type, not grid
  cells.
- A click anywhere on the row opens it: the chevron turns down and the
  message's body follows as an agent's reply reads, with its markdown,
  code and links, but without the `(inbox …)` line and the
  `<task_report/>` lines written for the model. It is no longer drawn
  as if the user had sent it. Another click folds it again, on the
  desktop with the same motion as a group of steps.
