### A message sent into a busy agent's turn no longer waits behind a long command

##### Fixed

- Sending a message into a working agent's turn (Send Now, or Enter on
  the empty prompt) now stops the command the agent is running, so it
  reads the message and answers within seconds. Before, the message was
  only read after the command ended, and an agent in a silent
  `sleep 590` stayed deaf for minutes. The command's result says a new
  message interrupted it, with what it printed so far. This works for
  local and cloud agents (a cloud machine needs this `aura` to stop the
  command; an older one still takes the message at its next step).
  Messages between agents and harness notices still wait for the step,
  and the user's own terminal commands are never stopped this way.

##### Changed

- `run_command`'s description tells agents that a foreground command
  stops early when the user sends a message, and to end their turn
  rather than sleep while they wait for other agents.
