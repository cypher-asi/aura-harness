### Queue and History links survive repo and branch renames

##### Fixed

- QUEUE's arrow, PR link, detail buttons and right-click "Open PR page"
  no longer open a page built from today's repo address and a recorded
  branch name, or a PR address cached before a rename. Each opens the
  PR or commit the queue recorded, by its GitHub node ID, resolved when
  clicked, so a renamed repo opens the same PR or commit under its new
  name and a recycled branch or rebound repo is never opened instead.
- Branch names show as they were pushed and are never links. A recorded
  PR keeps its number; a row recorded before links were tied to objects,
  or whose object GitHub no longer has, says "no verified link" in its
  details, and a click whose object can't be found says the link is
  unavailable.

##### Changed

- The merge queue records each PR's GitHub node ID (`PrRef::node_id`)
  and, for pushes to a single unambiguous GitHub remote, the head
  commit's node ID (`MergeEntry::commit_node`). Both are optional; old
  records read as before.
