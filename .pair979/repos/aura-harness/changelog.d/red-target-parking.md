### A required GitHub check red on the target parks entries instead of failing them

##### Fixed

- When a GitHub check the target requires fails on an entry's PR, the
  merge queue reads the same check on the target's tip. Failed there
  too, the target is red on its own: the entry waits, parked and
  uncharged, until the target moves, instead of failing and telling its
  author to fix on their branch what none of the entries broke. A check
  that passed on the tip, or whose result there can't be read, fails the
  entry as before.
