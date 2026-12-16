### QUEUE lists merges newest queued first, and its line reads the same everywhere

##### Fixed

- The QUEUE list is in reverse chronological order by when each merge
  was queued, the higher id first on a tie, under the day it was queued.
  Before, it was sorted by when each entry last changed, so a batch that
  split, an entry retried at a smaller size, one starting or one landing
  jumped to the top and the list looked shuffled. Now nothing moves;
  only new merges appear on top.
- An entry's "waits behind" text, IN FLIGHT's `#N in line` and its
  "starts in" estimate come from the queue's one run order, so they
  agree. A branch waiting out repeated failures no longer counts in IN
  FLIGHT's places or estimates, and IN FLIGHT lists the running merges,
  then the line in order, then parked or held ones.
