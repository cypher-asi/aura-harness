### A local git agent keeps your checkout in step with what lands

##### Added

- When a channel's coordinator runs on your computer, the hub keeps your
  own checkout in step with origin: local main fast-forwards after each
  landing in the merge queue (and every 5 minutes), one worker per repo,
  started again if it dies. The coordinator's new `local_git` tool shows
  whether main is in sync, behind or blocked and why, syncs on request, and
  checks out a member's branch in your checkout for review (`main` takes it
  back). The channel gets a short note when main moves or gets blocked.
- It never loses local work: main moves only by fast-forward, uncommitted
  changes the update would touch, a merge under way, or local commits not
  on origin stop it with the reason, and it never pushes or forces. Turn it
  off with `AURA_LOCAL_GIT=off`. See `docs/local-git.md`.
