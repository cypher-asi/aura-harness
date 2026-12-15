### Sending a queued message to a working agent reaches it at once

##### Fixed

- "Send Now" on a queued message, and Enter on an empty prompt, now put
  the message straight into the agent's running turn: it leaves the
  queue and shows in the chat at once, and the agent reads it before its
  next model call. It used to cancel the running turn and wait for it to
  wind down and a new turn to start before the message went anywhere,
  which took a noticeable while (longer on a cloud machine). Commands,
  `/compact`, `/build`, messages with attachments, and turns that no
  longer take input still stop the turn and run next, as before.
