### Reply to a chat message

##### Added

- Right-click a message in an agent's or a coordinator's chat, in the
  desktop app or the terminal UI, and pick **Reply**. A card right above
  the input (above the to-do drawer when it is open) shows who wrote the
  message and its first words; its close button cancels the reply.
- The next message sent carries the replied-to message as a markdown
  quote at its start (`> Replying to RUS561 (2026-12-06 14:03 UTC):`,
  the text cut to 12 lines and 600 characters), so the agent sees what
  is being replied to. The format is documented in `aura_ui::reply`.
  The chat shows the quote folded to one line over the message, and the
  queue panel lists a queued reply as `your reply to RUS561`.
- `@mentions` inside a reply's quote never route the message to a
  channel member; only the user's own words do.
