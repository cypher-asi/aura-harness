### A coordinator can stop and archive members while they start

##### Fixed

- A coordinator's `manage_members` `stop` and `archive` now work on a
  cloud member at any step of its start: waiting for its first work,
  preparing the project snapshot, making or claiming its machine,
  syncing its files, or held for a start's retry. They used to refuse it
  ("it isn't working", "it is starting or moving on a cloud machine"),
  so a member the user wanted gone kept booting and sat under ACTIVE.
  The start is cancelled wherever it is, its row stops showing
  "Starting", its queued work is dropped, and it never starts its first
  turn, even when the boot finishes or fails just as the cancel arrives.
- Taking back a starting member's only work with `assign` `withdraw`, or
  handing its todo to another member, cancels its start too. A member
  with other work waiting keeps starting.
- What a cancelled start had made is let go: a machine placed as the
  cancel came is brought back and destroyed, and a half-made one the
  fleet tracks is destroyed. A provision dropped while boxd was still
  making its machine, by a cancel or by the start timeout, now destroys
  that machine instead of leaving it billing with nothing tracking it.
- The `manage_members` and `assign` descriptions and the coordinator's
  prompt say a member can be stopped or archived while it starts.
