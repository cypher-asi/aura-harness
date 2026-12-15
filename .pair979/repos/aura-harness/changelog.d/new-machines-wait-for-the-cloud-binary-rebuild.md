### Cloud agents started while Aura rebuilds the cloud binary wait for it

##### Changed

- Right after launching a new Aura build, while the cloud binary is
  rebuilt in the background, a new cloud machine whose project snapshot
  has another build was given the build about to be replaced, then the
  rebuilt one again before a later turn. A start now waits for the
  rebuild while it prepares the project snapshot, saying so with the
  rebuild's log, and its machine gets the rebuilt build once. After 5
  minutes it stops waiting and goes on with the build there is.
