#!/usr/bin/env bash
# Moved to `repos/aura-harness/scripts/check_invariants.sh` with the `repos/` move
# (docs/monorepo.md, section 10). This hands on what still calls the old
# path (CI workflows, project settings); delete it once they name the new one.
exec bash "$(dirname "$0")/../repos/aura-harness/scripts/check_invariants.sh" "$@"
