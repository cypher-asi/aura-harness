### The merge history is never emptied

##### Fixed

- When an unreadable `merge-queue.json` was moved aside, the fresh queue
  thought no history was committed, and its next archive emptied
  `merge-history.jsonl`, losing every landed merge. A fresh or reset queue
  now counts the history's whole lines to know how much is committed, and
  an archive only ever appends to the history: when the history and the
  queue file disagree, the history is kept, a warning is logged, and the
  queue goes on. A torn last line is closed rather than cut, and an
  archive interrupted before its queue file was saved still writes each
  entry once.
