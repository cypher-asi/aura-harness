### Local channel agents at YOLO get your full filesystem access

##### Changed

- A channel agent running on this computer (a member, a coordinator, or a subagent of one) at `yolo` or `xyolo` now has the same filesystem access as you. Its commands run without the Landlock confinement and skip the command allowlists, and its file tools (`write_file`, `edit_file`, `read_file`, `run_command`'s `cwd` and the rest) accept any path you can reach, your own checkout included. Before, it could write only in its own worktree. Relative paths still resolve in its worktree, the git tools still refuse to commit, push or branch in your checkout, and switching it to `ask` or `strict` confines it again at its next call.
- The main chat agent, `aura -p` and eval runs, cloud members, and agents at `ask` or `strict` keep their limits as before. An app already running picks up the change once it restarts on the new build.
