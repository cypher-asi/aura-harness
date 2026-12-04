### QUEUE entries: actions in a right-click menu, agents by their code

##### Changed

- Hovering a QUEUE entry only highlights it. Its `run next`, `cancel`,
  `requeue` and `let run` no longer appear over the agent in the top
  right; they are in the entry's right-click menu, the same menu other
  rows use, with Open agent and Open PR page after them. The entry stays
  highlighted while its menu is open. In the terminal a right click
  opens the same menu, and its keys work once it is open.
- A QUEUE entry names the agent that pushed it by its code (`RUS376`)
  instead of `rust-engineer #376`, right-aligned like the other code
  columns, in the list and in the entry's detail. Clicking the code opens
  the agent in the main panel, as clicking a code in the chat does.
