### Reconnects and node updates show every stage as it happens

##### Fixed

- A cloud agent's reconnect, and an update of its node to the hub's
  aura, now list every stage in the chat's console as it runs, with the
  same marks as a start: claiming the node, each retry with its attempt
  and delay ("retrying in 5s (attempt 2 of 5)") and why the last try
  failed, then reattaching to its turn, or noting that the turn ended
  meanwhile and collecting its reply. An update lists checking the
  node's version, uploading the build (its size and speed), checking it
  starts, installing it, restarting the node and claiming it again. A
  check that holds an update off says why on each stage it skips.
- The console's progress bar fills only with work done, from finished
  stages and an upload's bytes. It no longer draws two-thirds full while
  reading 0%.
- "No news for 15s" names the stage it waits on, and says when that
  stage takes longer than usual.
- A member's row shows the stage, as its start does:
  `Reconnecting 3/9 · Uploading build 40% · 18s`.
