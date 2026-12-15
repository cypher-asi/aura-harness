### The merge queue keeps the output of a failed check step

##### Fixed

- A failed build or test leaves the end of its output in the queue's
  run record (`merge-runs.jsonl`: its last 30 lines, at most 4,000
  characters), so the error reaches the hub's copy of a cloud runner's
  runs and `queue_status`'s `recent_runs` instead of staying on the
  runner. Before, the record kept only the first line, such as "build
  `bash .aura/queue-check.sh build` ended with exit 1". The agent whose
  entry failed gets that output once, fenced, also when the failure
  has no excerpt of its own. Records from before still read.
