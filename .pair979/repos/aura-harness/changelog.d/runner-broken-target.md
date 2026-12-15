### The queue no longer shows the target broken after a runner landed past it

##### Fixed

- While a cloud runner lands, the hub's queue takes the runner's report
  of a broken target, or none, with every mirror. Before, a report the
  hub made while it landed itself stayed on the queue tab once the runner
  took over, since only the hub's own landing loop ends a report when
  the target moves: `main` read as broken at an old commit after several
  green landings. A hold made by hand stays the hub's own.
