### The thinking preview is twice as tall and opens to the whole thought

##### Changed

- While the model thinks, the preview under `⬢ Thinking…` shows the last six rows of its thought instead of three, in an agent's chat, a channel's chat and a member's chat, in the terminal UI and the desktop app.

##### Added

- A `▸ show all thinking` row under the preview opens the whole running thought, the turn's other thoughts in the same run of steps and the group they share right in the conversation, where they scroll and keep streaming; it turns into `▾ hide thinking`, which folds them back to the preview. While they are open, the next thought after a tool call starts open too. On the desktop the row is clickable and the steps fold with the chat's usual motion.

##### Fixed

- A thought opened inside a folded running group of steps showed neither the thought nor a preview; it is previewed now.
