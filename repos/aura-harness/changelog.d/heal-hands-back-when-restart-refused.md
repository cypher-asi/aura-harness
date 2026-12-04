### A stuck runner whose machine can't restart it is handed back at once

##### Fixed

- When the merge queue's cloud runner lands nothing for 5 minutes and its
  machine can't restart it in place (a node from before
  `/v1/queue/restart`), the app now hands the queue back to this computer
  right away. It used to start the runner again, which only reconnected
  to the same stuck runner, so merges waited 10 more minutes for the
  hand-back.
