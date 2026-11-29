### Aura's commits credit both the agent and you

##### Added

- Every commit aura makes now credits the agent that wrote it and the
  user it works for. By default the agent is the author, as
  `<CODE> (aura)` with the GitHub App bot's address, and you are a
  co-author through `Co-authored-by:` with your GitHub noreply address.
  Each commit that reaches `main` then counts on your GitHub contribution
  graph. Before, almost none of aura's work did: agent commits were the
  bot's alone, and queue merges used an address GitHub can't link to
  anyone.
- This covers `git_commit`, `git_commit_push`, `git_ship` and the merge
  queue's merge commits, on cloud machines and locally. Cloud machines
  get it from the hub.
- GitHub's new **Commit credit** setting in the Integrations panel
  flips it (`user-author`) or drops the co-author (`no-trailer`).
- When your GitHub account isn't known (no token in the panel and no
  `gh auth login`), commits go on as before and a warning in the log says
  what to set.
