### Loading chats say what they wait for; empty chats say so

##### Changed

- A chat that takes a moment to load now shows a small spinner and
  "Loading…". After a second it says what it is waiting for, and for
  how long: reconnecting to or starting the agent's cloud machine (with
  its current step), restoring after a restart, or loading the chat's
  history. A chat that loads at once still shows nothing in between,
  and you can type the whole time. The terminal tab shows the same.
- A chat with no messages says "No messages yet. Type below to
  start." An empty channel still shows its welcome instead.
