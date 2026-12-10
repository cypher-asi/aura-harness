### Commands and terminals no longer see the node's secrets

##### Security

- Agents' commands (over pipes, as shell scripts and in a terminal), the
  user's terminal and the node's `/ws/terminal` shell now start with an
  allowlist of the node's environment, not all of it
  (`aura_exec_tools::child_env`). Before, they could read the node's auth
  token, model keys and anything a `.env` file loaded. What passes: the
  basics (`PATH`, `HOME`, `USER`, `SHELL`, `TERM`, locale, `TZ`, temp
  folders), the XDG and display variables, proxies and certificate
  bundles, Cargo's and rustup's settings, the Rust, Node, Python, Go and
  JVM toolchain homes and caches, git's identity, and Windows' system
  variables. A name with `TOKEN`, `SECRET`, `PASSWORD`, `CREDENTIAL` or
  `KEY` in it never passes. What each command sets itself (its tags,
  scratch folders, cloud build and vault settings) is unchanged.
- `SSH_AUTH_SOCK` no longer reaches them, so a command can't use the
  user's SSH agent: `git fetch` over SSH or a Cargo git dependency over
  SSH from `run_command` fails, and so do the terminals'.
- The harness's own git in an agent's workspace or the hub's project
  (the `git_*` tools, Safe Workspace, the cloud patch and pull, worktree
  isolation, the release feed and the REPO tab's reads) runs with
  `core.fsmonitor=false` and `core.hooksPath=/dev/null`, so a hook or
  fsmonitor an agent wrote into `.git` doesn't run in the harness. Git
  LFS's `pre-push` hook doesn't run on `git_ship`'s push either.
