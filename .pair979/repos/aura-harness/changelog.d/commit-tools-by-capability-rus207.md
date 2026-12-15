### Rebuilding the cloud build no longer takes every machine's ship tools away

##### Fixed

- Every rebuild of the cloud build (and the hub rebuilds it after its
  own restart) made each machine's build differ from the hub's, so each
  agent lost `git_ship` and its commit tools until its machine was
  updated at an idle moment, which a busy agent might not have for many
  turns. Now only a machine too old to report its build (or without
  `git_ship`) runs without them; a newer one keeps its tools and is
  updated when next idle.
