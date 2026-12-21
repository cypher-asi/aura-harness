### The merge queue calls the target broken only on proof

##### Fixed

- When an entry's tests fail, the queue reruns them on the plain target.
  It now parks the entry and reports the target broken only when that
  rerun's own output shows one of those tests failing there. A rerun that
  is cut off, fails to build or fails other tests is reported as exactly
  that, with nothing parked. The entry's failure keeps the end of the
  rerun's output, and so does its run record.
- The rerun on the target starts from a clean tree: files the merge's
  check left untracked, such as a stray changelog fragment, are removed
  first.
