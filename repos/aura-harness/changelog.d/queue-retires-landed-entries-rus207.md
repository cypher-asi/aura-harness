### The merge queue retires entries that landed already

##### Fixed

- A copy of an entry queued again after it landed, usually with its
  branch deleted, failed with "couldn't find remote ref" and told its
  agent to fix it, and kept raising overlap warnings against other
  agents' work. An entry whose branch is gone and whose commit is on the
  target is now marked merged when it runs.
