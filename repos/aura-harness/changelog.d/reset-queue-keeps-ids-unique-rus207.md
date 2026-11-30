### A reset merge queue never gives an id twice

##### Fixed

- A queue whose `merge-queue.json` was missing or moved aside as
  unreadable numbered its entries from `q1` again, giving ids that
  entries in the merge history already had. A fresh or reset queue now
  starts numbering past the highest id in `merge-history.jsonl`, and past
  any id or `next_seq` still legible in the unreadable file.
