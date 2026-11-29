#!/usr/bin/env bash
# The merge queue's check moved to `.aura/queue-check.sh` with the `repos/`
# move (docs/monorepo.md, section 10): it serves every project under
# `repos/`. The queue reads its check command from the target branch's
# config or the project's settings, so whatever still names this path is
# handed on, with the same arguments, from the repo's top. Delete it once
# main's `.aura/merge-queue.toml` and the project settings name the new
# path.
exec bash "$(dirname "$0")/../.aura/queue-check.sh" "$@"
