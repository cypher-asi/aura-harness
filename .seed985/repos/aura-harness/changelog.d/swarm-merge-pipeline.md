### SWARM's graph shows how work reaches main

##### Added

- Under the machines, the SWARM tab's graph now draws each agent's
  branch with its entry in the merge queue, the queue's runner with
  every entry under test, and the target branch with its newest
  landings, wired in that order. Before, the runner's box stood alone
  with no wire, named only the first entry of a batch, and branches and
  main were not drawn.
- When the queue runs a tree of checks (`leaves` above 1), each leaf is
  a box between the branches and the runner, with the entries it holds
  and whether it waits, checks, narrows a failure down or passed. The
  queue records where each entry is in its tree for this.
- A click on an entry in the graph opens its details, on the runner or
  an idle leaf the runner's panel, and on the target the repo's page.

##### Changed

- Wires that keep clear of each other share a row under their layer,
  so the graph is shorter, and a wire that skips a layer runs down the
  graph's right edge instead of being left out.
