### Merge queue batches land when GitHub is slow to show a push, and the PR scan stops queuing the queue's own commits

##### Fixed

- A batch that passed its checks could land nothing: right after the
  queue pushed each tested commit to its PR's branch, it read the PRs,
  and GitHub still showed the old heads for a few seconds, so the batch
  ended (q831 and q832 on 2026-12-04). The queue now reads a PR again
  for up to about 30 seconds while it still shows the head from before
  the queue's push. A real push by someone else, or a closed PR, still
  stops the landing at once. A single entry's landing waits the same
  way instead of merging and checking the entry a second time.
- The scan of GitHub's open PRs added entries the queue never needed
  (q858): it queued a PR whose head was a merge commit the queue had
  pushed itself, while that branch's entry was running or after a batch
  ended. It now skips a PR whose branch has an entry running, or whose
  head the queue committed. The branch's own entry also keeps its head.
- A failed batch's note on its entries, and its log line, name the
  tests that failed, so a test that fails only under a batch's load is
  named where it shows.
