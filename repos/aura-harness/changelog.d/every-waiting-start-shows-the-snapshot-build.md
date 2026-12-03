### Every agent waiting on a project snapshot build shows it

##### Fixed

- A cloud agent started while another start was building its project
  snapshot showed only that it was preparing the snapshot, with a clock,
  for as long as the build ran: no builder, step, output or cargo
  progress. Only the start that began the build showed it, and nobody
  did once that start stopped waiting. Every waiting agent's boot
  console now shows the build as it goes, and one that starts waiting
  mid-build is first shown what the build said so far, its last 40
  lines of output and the step it is on.
- On the desktop, a running boot console's clock, its step's time, the
  clock of what it waits on and its "no news for" label stayed as they
  were first drawn, and moved again only after switching chats. They
  now keep moving, as they do in the terminal.
