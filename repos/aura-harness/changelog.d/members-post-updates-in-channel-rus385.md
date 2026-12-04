### Members post their own updates in the channel chat

##### Added

- A channel's members now post in its chat under their own name: the result
  of a finished task (its report's opening sentence or two), their work
  landing in or failing the merge queue, and, with the new `post_to_channel`
  tool, a blocker, a decision, something only the user can do, or a finding
  that changes the plan. Cloud members post through their hub.
- The harness filters every member post: no progress, status, logs or tool
  output, at most two sentences and 300 characters, and never the same news
  twice. The rule and its decisions are in `docs/agents.md`.

##### Changed

- The coordinator no longer repeats in the chat what a member posted. A
  member's report to it opens with the exact text posted, and it adds only
  what no member said: choices across members, overall status, and what only
  the user can do.
