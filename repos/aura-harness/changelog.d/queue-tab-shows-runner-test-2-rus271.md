### The QUEUE tab shows the entry the cloud runner is testing

##### Fixed

- While the cloud runner landed a repo, the QUEUE tab and the
  coordinator's `queue_status` could show every entry as "queued" with
  nothing under test. The hub's copy of the runner's queue refused to
  take in a running entry; it now takes the runner's state as it is, so
  the entry under test shows as testing, and for how long.
- The runner numbered entries on its own, so asking to prioritize `q808`
  was refused with "q15 is under test" and cancelling `q811` answered
  "q17 cancelled". The hub now names every entry and the runner takes
  its names, including for entries it already had; answers about an
  entry already under test are given in the hub's id.
- A push of a branch while the runner tested it could leave that branch
  waiting twice. The older of two waiting entries of a branch now fails
  as superseded by the newer push, and such a push is one new entry.
- Each waiting or testing entry's last line says what it waits for
  ("being built and tested on the cloud runner", "next, after q15
  finishes testing", "waits behind q16 and 2 more", "waits for main to
  be fixed"), also as `waiting_for` in `queue_status`, instead of "on
  GitHub", "overlaps 2" or a bare commit hash. Those, and the commit,
  are in the entry's detail.
