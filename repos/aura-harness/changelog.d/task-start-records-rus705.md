### Start tasks with local task records present

##### Fixed

- `git_start_task` keeps untracked `.aura/tasks/*.json` records in place without blocking a new branch. Other untracked files and changes to tracked records still block the start.
