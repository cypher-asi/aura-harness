### Merge queue: the same landing always builds the same merge commit

##### Fixed

- The merge queue now writes each merge commit from its tree with fixed
  parents (main's tip, then the agent's head), the queue as committer,
  the credited agent as author, the entry's fixed message and
  `Aura-Queue-Entry` trailer, and both dates taken from the later parent
  instead of the clock. A run tried again after it was cut off, or after
  a runner restart, builds the very same commit id for the same main tip
  and agent head, so it can never stack a second merge on the first
  (roadmap 3.4).
- A retry whose head is already on main records the queue's own merge
  that landed it, not main's current tip, even when main has moved on.
- A branch whose tip is a merge the queue made (pushed there by a queue
  from before q881, as with q874 and q883) is no longer merged again:
  the queue lands the agent's own head under it, closes the PR with a
  comment, and deletes the branch. In a batch such an entry runs on its
  own.
- q883's two merges on main came from a runner still running a build
  from before q881; runners need a build at or after q881.
