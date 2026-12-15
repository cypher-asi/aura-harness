### Clear the merge queue's history from the QUEUE tab

##### Added

- A channel's QUEUE tab has a `Clear the history` link under the hold
  while there are finished merges. It asks to confirm (`y`; any other
  key cancels), then clears every merged, failed and superseded merge
  from view. Waiting, parked and testing merges are never touched.
- Nothing is deleted: the finished merges move to `merge-history.jsonl`,
  which only grows, and the queue file records the clear (who, when,
  how many merges, and where the shown history now starts). The tab shows
  `History cleared by … <when>`, and merges that finish later show as
  before. Ids keep growing after a clear, and after a reset of the queue
  file.
- A cloud runner's queue is not cleared, and the hub doesn't take back
  merges that finished there before the clear.
