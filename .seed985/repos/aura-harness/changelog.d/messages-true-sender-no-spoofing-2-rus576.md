### Messages show and record their true sender

##### Fixed

- A member's chat no longer shows a harness delivery as the user's. The
  digest of messages that arrived while a member worked ("6 messages
  arrived while you worked…") was drawn under the user's name and
  avatar; it is now a harness notice listing each sender's headline, in
  the terminal and the desktop app, and so is the same digest replayed
  from an older record.
- Every prompt carries who it is from (the user, another agent by its
  code, or the harness), set where the harness makes it. The chat, the
  Record panel, the channel's HISTORY, the saved queue, the record, the
  cloud machine's record and its copy back all keep it, so history and
  replay show the same sender. Prompts the harness writes for a user
  action (`/init`, the plan build prompt) show as the harness.

##### Security

- An agent can no longer pass for the user, the harness or another
  agent. The sender of `send_to_agent`, `assign`, replies and subtasks
  is the authenticated caller, never a field it supplies; a line in an
  agent's message that opens like the harness's framing (an inbox
  header, `Harness notice:`, a steering label, a `<task_report …/>` tag)
  is quoted with `> `, so it can't pose as another sender or close a
  coordinator's todo. Member and coordinator prompts say how to tell
  the user's words from relayed messages.
- The hub refuses mail a cloud machine sends as another machine's agent
  or one of the hub's own, and names senders it holds by the
  directory's name. A cloud node takes the shared peer token only on
  `/v1/mesh/mail` (no longer on the hub's `/v1/mesh` socket), refuses a
  peer's mail sent as the hub, as an agent held there or as another
  node's agent, and keeps senders' names to one line.
