### A force-sent message reaches a working agent at once

##### Fixed

- Sending a queued message now (Send Now, or Enter on the empty prompt)
  to a working agent took 7 to 10 seconds to reach it: the agent only
  read it once its current model call ended. Now the call stops for
  the message, keeping what it had finished, and the agent reads and
  answers it within a second, with no further nudge. A tool call the
  stopped call had written but not run says so to the agent. This works
  in the desktop app and the terminal, for local and cloud agents (a
  cloud machine needs this `aura`; an older one reads the message after
  its call, as before). Messages between agents and harness notices
  still wait for the agent's next step.
