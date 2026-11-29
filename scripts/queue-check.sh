#!/usr/bin/env bash
# The merge queue's check moved to `.aura/queue-check.sh` with the `repos/`
# move (docs/monorepo.md, section 10). The queue reads its config from the
# target branch, so the commit that moved it is checked with the old
# command: this hands it on. Delete it once main's `.aura/merge-queue.toml`
# names `.aura/queue-check.sh` (it does from the move on).
exec bash "$(dirname "$0")/../.aura/queue-check.sh" "$@"
