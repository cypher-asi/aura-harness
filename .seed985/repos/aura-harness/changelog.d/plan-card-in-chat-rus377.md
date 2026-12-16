### A plan shows as a card in the chat, which opens it

##### Changed

- When a channel member starts planning a task, its chat no longer says
  "Planning first: this turn researches the task and writes a plan…".
  It still switches to plan mode.
- The plan an agent writes shows in its chat as a card of its own, in
  place of the `create_plan` step: "Creating plan..." with a moving
  shimmer while it is written, then "Created Plan", over the plan's
  title, with a chevron on the right. It lights under the pointer.
- Clicking the card opens the plan over the chat: its title, overview,
  to-dos and body. Esc, a click outside it or its close button closes
  it. A plan saved on this computer is read from its file; a cloud
  agent's plan, or one still being written, from what the agent wrote.
