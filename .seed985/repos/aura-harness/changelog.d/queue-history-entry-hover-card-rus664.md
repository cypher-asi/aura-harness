### Merge hover card in QUEUE and HISTORY

##### Added

- Hovering a merge's title in a channel's QUEUE, or a landed merge's
  name in HISTORY, underlines it and opens the member card's hover
  popup with what the merge contains: the todos it delivered with the
  member who did each, its commits (short sha and subject, `+N more`
  past five), its PR, branch, owner, when it was queued, tested and
  landed or failed with how long it waited and ran, its merge commit,
  the runner that tested it and why it failed. A click on the title
  opens the entry as its row does.
- The hub records a queued push's own commits beside its files when it
  scans the branch (`overlap::scan_branch`, `MergeEntry::commits`), and
  the todos the pushing member's current assignment is for
  (`Origin::todos`, from the inbox), and sends both in the queue's view
  (`MergeEntryView::commits`, `commit_count`, `todos`). The runner
  mirror keeps them when the runner's copy has none. Nothing is fetched
  on hover.
