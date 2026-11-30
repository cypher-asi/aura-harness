### Coordinator turns stopped rewriting the prompt cache

##### Changed

- The coordinator's channel block no longer includes who is working.
  That status is a line at the top of the turn, so a member changing
  state no longer rewrites the cached system prompt. A compaction pass
  that saves under 10% is discarded, and another pass waits until the
  transcript grows, so a full history is not trimmed on every sampling
  iteration. Several replies owed to one sender, and prompts queued for
  a coordinator, become one turn. A spent plan parks the owed work until
  a model call works again. A cancelled queue entry is its own failure
  and does not ask the agent to ship again.
