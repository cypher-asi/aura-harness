### The merge queue lands PRs it never heard of

##### Fixed

- A PR pushed by hand with plain git or `gh`, or from an old cloud
  machine whose push named no commits, used to sit open on GitHub with no
  queue status. The hub now checks each repo's open PRs when its queue
  opens and every 5 minutes after. It queues each `aura/<slug>-<code>`
  PR whose head it hasn't seen, as that agent's. On the QUEUE tab these
  entries say "Found on GitHub".
  - Drafts, forks, the target branch, and heads already queued, landed or
    failed are left alone.
  - A branch whose code names no agent is skipped with a warning.
  - A refused GitHub sign-in says how to fix it, and never stops the
    queue.
