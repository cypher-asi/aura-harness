### Leftover member branches clear themselves, a diverged main recovers

##### Fixed

- Local member branches (`aura/<definition>-<id8>`) no longer pile up.
  After each check the local git worker deletes those no live member
  owns, no worktree has checked out and origin doesn't have, but only
  when every commit on them is also on another branch or tag, so no
  work is lost. Each deletion is logged with its commit in `aura.log`,
  and the channel gets a note counting them.
- A local main with commits origin lacks, while origin moved on, no
  longer stays stuck. Its commits go onto `aura/recovered-<target>-<sha8>`
  and main follows origin again, under the same checks as a
  fast-forward; the channel note names the branch. Set
  `AURA_LOCAL_GIT_RECOVER=off` to leave a diverged main alone.
- Worktrees of archived or removed members are released at startup, so
  they no longer hold their branches.
- A new member in a repo without `origin` starts at the local target
  branch, not at whatever the shared checkout has checked out.
- Member-worktree tests' git calls can no longer reach a repository
  above the temp folder, where they could leave stray member branches
  in the checkout the tests ran from.
