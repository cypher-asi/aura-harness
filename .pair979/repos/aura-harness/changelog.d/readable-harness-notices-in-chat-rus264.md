### Harness notices read as quiet lines in the chat

##### Fixed

- A notice the harness gives an agent, which starts a turn (merge queue
  changes, a failed merge, a finished background task, and the rest),
  used to show in the chat as the user's message, raw: its `Harness
  notice:` label, machine tags such as `<queue_landed .../>` with full
  shas, and the instructions meant for the agent. Both the terminal and
  the desktop now draw it as quiet system lines: one line per merge
  queue change (entry, outcome, PR, owner, branch, short merge sha, and
  why a failed or parked entry stopped), and for any other notice what
  happened, without its tags, output excerpts or instructions. Only the
  display changes: what the agent receives is word for word the same
  (`aura_ui::notice`).
