### The invariant check passes on main again

##### Fixed

- `scripts/check_invariants.sh` passes again. The merge queue's start
  commit now runs its `git` through the queue's own `git.rs`, with its
  subcommand allowlist, blocking callers included, instead of a `git`
  process of its own.
- The keyring thread's `Reply::complete` is declared as a name clash in
  the `.complete(` band (aura-auth can't reach a model), and the desktop
  supervisor's relay tests moved into `relay/tests.rs`.
