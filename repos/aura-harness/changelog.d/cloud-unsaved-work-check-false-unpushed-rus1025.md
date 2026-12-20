### A fresh cloud member no longer reads as holding unpushed commits

##### Fixed

- A coordinator's `cloud_status`, archive and `cloud_replace` listed the
  newest 50 commits of history as unpushed on every managed cloud
  machine, work or no work: its checkout is seeded from a bundle and has
  no remote to compare against. The check now compares against the
  commit the machine was seeded with, so only commits made there are
  listed. A checkout with nothing to compare against reads as not
  checked, never as clean. Machines pick this up with the next published
  node image.
- A cloud member whose checkpoint the machine can't take (managed work
  recovery is not set up on it: "managed repository recovery access
  unavailable or unverified") now has its work read all the same. The
  failed checkpoint names the branch and lists the unpushed commits and
  changed files, so archiving or replacing an idle cloud member with
  nothing to lose goes through without `accept_loss`, and one with work
  is refused naming that work instead of "what it holds couldn't be
  read". The checkpoint itself still fails until recovery is set up.
