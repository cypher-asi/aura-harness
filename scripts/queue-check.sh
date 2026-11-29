#!/usr/bin/env bash
# queue-check.sh: the merge queue's build and test, run only for the
# projects an entry changes.
#
# Usage: bash scripts/queue-check.sh build|test
#
# The repo holds two Cargo workspaces (docs/monorepo.md): the harness at
# the root and the gateway in `gateway/`. The queue checks an entry on
# its trial merge, made with `--no-ff`, so `HEAD^1` is the target and
# `HEAD^1..HEAD` is what the entry brings:
#
# - a path outside `gateway/` changed: the harness's check runs;
# - a path under `gateway/` changed: the gateway's check runs;
# - both, or HEAD is not a merge (run by hand, or a fast-forward): both
#   run, so the script never skips a check it can't rule out.
#
# The queue also says which target commit it merged onto, as
# `AURA_QUEUE_BASE`; then `AURA_QUEUE_BASE..HEAD` is what changed. A batch
# of entries is tested on its last merge only, whose `HEAD^1` is the merge
# before it, so `HEAD^1..HEAD` would miss the entries before the last.
#
# The gateway's check is skipped while `gateway/Cargo.toml` doesn't exist.
#
# Run from anywhere; exits with the first failing check's status.

set -euo pipefail
cd "$(dirname "$0")/.."

GATEWAY_DIR=gateway

usage() {
    echo "usage: $0 build|test" >&2
    exit 2
}

[[ $# -eq 1 ]] || usage
case "$1" in
    build) harness=(cargo build --workspace) ;;
    test) harness=(cargo test --workspace) ;;
    *) usage ;;
esac
gateway=(cargo "$1" --manifest-path "$GATEWAY_DIR/Cargo.toml" --workspace)

# Which projects HEAD changes: "harness", "gateway", one per line; both
# when it can't tell.
changed_projects() {
    local base='HEAD^1'
    if [[ -n "${AURA_QUEUE_BASE:-}" ]]; then
        base=$AURA_QUEUE_BASE
    elif ! git rev-parse --verify --quiet 'HEAD^2' >/dev/null; then
        printf 'harness\ngateway\n'
        return
    fi
    local files
    if ! files=$(git diff --name-only "$base" HEAD); then
        printf 'harness\ngateway\n'
        return
    fi
    if [[ -z "$files" ]]; then
        printf 'harness\ngateway\n'
        return
    fi
    if grep -qv "^${GATEWAY_DIR}/" <<<"$files"; then
        echo harness
    fi
    if grep -q "^${GATEWAY_DIR}/" <<<"$files"; then
        echo gateway
    fi
}

projects=$(changed_projects)

if grep -qx harness <<<"$projects"; then
    echo "queue-check: harness: ${harness[*]}"
    "${harness[@]}"
fi

if grep -qx gateway <<<"$projects"; then
    if [[ -f "$GATEWAY_DIR/Cargo.toml" ]]; then
        echo "queue-check: gateway: ${gateway[*]}"
        "${gateway[@]}"
    else
        echo "queue-check: gateway: no ${GATEWAY_DIR}/Cargo.toml yet; skipped"
    fi
fi
