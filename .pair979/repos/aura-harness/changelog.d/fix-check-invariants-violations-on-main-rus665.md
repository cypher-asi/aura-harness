### Invariant check passes on main again

##### Fixed

- `scripts/check_invariants.sh` passes again. The merge queue's `sh` checks are allowed at their new path, `checks/mod.rs`. The hub reads whether its tree is clean through the cloud engine's declared project reads (`delta.rs`) and no longer runs its own `git`. The runner's build cache publisher is a declared exception, and the script pins its git subcommands.
