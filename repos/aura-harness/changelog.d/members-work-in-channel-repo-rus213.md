### New channel members work in, and ship from, the channel's repo

##### Fixed

- A member a local channel starts works in a git worktree of the
  channel's repository, but its prompt only named the project folder, so
  it wrote there, hit the sandbox, and took its own checkout for a
  sandbox it couldn't ship from. Its `<channel>` block now names its
  checkout as where its tools run and where it ships from, and the
  coordinator is told each member has its own checkout, so briefs name
  files by their path inside the project.
- A new member's branch starts at `origin`'s merge queue target instead
  of whatever the shared checkout has checked out, often an older
  member's task branch. Its first `git_start_task` no longer refuses over
  the other member's unpushed commits, and its ships no longer carry them.
- Commands run confined (`yolo`) in a member's worktree may write the
  worktree's git dirs, which sit in the main repository, so `git add` and
  `git commit` through `run_command` work there.

Members started before this keep their folders; the hub only needs a
restart to give them the new prompt.

##### Internal

- The desktop tests read a hosted side panel's words from its view, as
  the window paints them, since its grid cells are blank; the tests of
  the grid path run with hosted panels off. The side-panel plan test
  opens TASKS first, as a plan no longer switches tabs. These had been
  failing on main and turning every entry away.
