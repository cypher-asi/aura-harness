### Busy agents work through their messages faster

##### Changed

- What waits for a busy agent goes in together: when its turn ends, the
  messages behind the first queued item start as one turn, up to 20
  messages or 24,000 characters, instead of a turn each. A member's
  folded turn says how many messages it holds; when more than one
  sender asked something it answers each on its own line, and each
  sender gets only its own part as its reply. The user's messages,
  commands, builds, new tasks and the software factory's ship step
  still start on their own.
- Urgent work waits ahead of the rest of an agent's queue: the user's
  own messages and commands, the coordinator's requests, and the merge
  queue's conflict warnings, failures and broken-target notices. Other
  messages wait behind them in the order they came.
- The merge queue keeps one notice per branch waiting: a newer conflict
  warning or the entry's failure takes the place of the one still
  queued, and a new push of the branch, its landing or its cancel drops
  it.
- Overlap heads-ups are only a line in both agents' chats. They no
  longer start a turn or ask the two agents to agree who lands first:
  the queue lands one entry at a time and warns the one whose merge
  would conflict. A change someone makes to an agent's queue entry by
  hand is a chat line too. Heads-ups saved by an earlier build are
  dropped at restart, with a note in the chat saying how many.
- The coordinator sees how much waits for each member: `N queued` on
  its line in `<members_now>`, `queued` in `list_agents` and
  `get_agent_state`, and `assign` to a busy member says how many items
  are ahead of the new task. It gives separate work to a new member
  rather than one with work queued. Members ask each other only what
  the other alone knows.

##### Fixed

- The chat's queued panel no longer calls a harness notice "your
  message": it reads `notice`, with what it is about as its headline,
  and the header counts `N notices`. A message or notice that waits
  ahead of the rest says `· urgent`.
