### The merge queue keeps its GitHub login

##### Fixed

- The merge queue's pushes, fetches and `ls-remote`s now sign in with
  the token its `gh` already uses (the Integrations panel token,
  `GH_TOKEN`/`GITHUB_TOKEN`, else `gh auth token`), passed to git for
  that one command through an in-memory credential helper. They no
  longer depend on whatever credential helper git finds in the hub's
  environment, which could come back empty while `gh` still worked:
  the final push of a tested merge then failed with "could not read
  Username for 'https://github.com': terminal prompts disabled". The
  token is never written to disk, never on a command line, and never
  in a log; the user's own helpers are not asked for it or told to
  store it. When `gh` stops answering, the last good token is reused
  from memory.
- A push GitHub refuses for the login now holds the queue and keeps the
  entry's place, instead of failing the entry and telling its agent to
  fix it.

##### Added

- The queue checks its push access with a dry-run push when it starts
  and before each step while entries wait. While the login is refused,
  the Queue tab says "GitHub login for the queue has expired: run
  `gh auth login`" and nothing is tested; the hold ends on its own once
  the login works again.
