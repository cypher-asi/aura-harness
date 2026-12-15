### Plans stay out of commits at any depth

##### Fixed

- `git_commit`, `git_commit_push` and `git_ship` left only the
  workspace's top `.aura/plans/` out of a commit. When the plan tool
  wrote a plan in a project folder below the repository's top
  (`app/.aura/plans/…`), that plan was staged and committed. They now
  leave out every `.aura/plans/` folder, at any depth.
