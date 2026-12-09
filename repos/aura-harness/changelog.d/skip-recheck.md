### The merge queue no longer checks code its pre-ship check just passed

##### Changed

- A merge runner remembers the checks its pre-ship checks passed, by the
  checked commit's tree and the target commit it was merged with. When
  the queue's merge of the entry is that same tree on that same target
  commit, it lands without running those checks again, and says so in
  the entry's result. A moved target, a batch or a restarted runner
  checks everything as before.
- This repo's pre-ship check runs the queue's build and then its test
  (`bash .aura/queue-check.sh build && bash .aura/queue-check.sh test`),
  so a ship that passes it usually lands without a second build.
