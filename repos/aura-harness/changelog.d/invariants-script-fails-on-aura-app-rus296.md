### The invariants check passes again with the build's commit stamp

##### Fixed

- `scripts/check_invariants.sh` failed on main: aura-app's build script
  runs `git` to stamp the binary with the commit it is built from, and the
  §1 rule allowed no such call there. That build script is now a declared
  exception for this one file, pinned to its three read-only calls
  (`rev-parse --short=12 HEAD`, `symbolic-ref -q HEAD`,
  `rev-parse --git-path`), and recorded in `docs/invariants.md`.
