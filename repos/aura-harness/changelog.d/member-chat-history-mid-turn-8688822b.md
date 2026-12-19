### A working member's chat opens with its whole history

##### Fixed

- Opening a channel member that is at work, from MEMBERS or anywhere
  else, showed only what the app had heard of it since its turn began,
  often a single `policy: run_command allowed by …` line, with no way
  back to the rest of its conversation. The session now sends the
  member's history whenever the app asks for a chat it does not hold,
  marked as a turn in flight, and the chat keeps its live tool calls,
  thought and streaming reply while it loads, so it shows the earlier
  messages and goes on showing the turn as it runs.
