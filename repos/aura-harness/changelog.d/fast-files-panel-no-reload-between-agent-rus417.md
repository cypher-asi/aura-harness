### The Files panel shows at once when you switch agents

##### Fixed

- Opening an agent for the first time no longer shows "No workspace yet."
  in the Files panel before its files appear. The app used to send the
  panel's folder only after it had opened the agent and read its whole
  chat. It now sends the folder first: in a timed switch the folder
  arrived 0.5 ms after the select instead of 6.9 ms, ahead of the chat
  rather than after it.
- Switching between agents of the same project shows the project's file
  tree straight away, with its open folders, highlight and scroll. Each
  agent works in its own checkout (a member's worktree, a cloud
  machine's clone), so the tree then moves to that checkout and updates
  quietly; a cloud agent's tree stays until its machine has listed it.
- An agent of another project, or of none, never shows this project's
  files. Its panel stays blank while its files are read, says "Loading
  files…" (or "Reading the machine's files…") once that takes longer
  than 150 ms, and says "The workspace is empty." only once it has been
  read.
