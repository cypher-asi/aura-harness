#!/usr/bin/env bash
# queue-check.sh: the merge queue's build and test, run only for what an
# entry changes.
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
# A batch of entries is tested as one commit built on the target by
# merging each entry in turn, so `HEAD^1` is the batch's previous merge,
# not the target. The queue then exports `AURA_QUEUE_BASE`, the target
# commit the batch was built on, and the script diffs `AURA_QUEUE_BASE..HEAD`,
# the union of the batch's entries, instead.
#
# Within the harness only the crates an entry can break are checked: the
# workspace members whose folders it changes, and every member that
# depends on them (normal, build or dev edges, through `cargo tree
# --invert`). The whole workspace is checked when the entry changes what
# every crate builds with (the root manifest, `Cargo.lock`, the
# toolchain, lint and cargo config, `scripts/`, `workspace-hack/`, the
# queue config, or a file outside every crate), when it can't tell, or
# when `cargo tree` fails. An entry that only changes docs, changelog
# fragments or plans checks nothing in the harness.
#
# Tests run with cargo-nextest when it is installed, doctests after them
# with `cargo test --doc`; else with `cargo test`. They stop at the first
# failing test, except while the queue tests a batch (`AURA_QUEUE_BATCH=1`):
# then every test runs (`--no-fail-fast`), so the batch's bisection sees
# each failure, not only the first.
#
# Switches: `AURA_QUEUE_SELECT=0` checks the whole harness workspace;
# `AURA_QUEUE_NEXTEST=0` tests with `cargo test`.
#
# The gateway's check is skipped while `gateway/Cargo.toml` doesn't exist.
#
# `aura-db/`, the Postgres data layer, is a project of its own too (its own
# workspace, docs/monorepo.md section 10.7): a change there runs its own
# check, skipped while `aura-db/Cargo.toml` doesn't exist, and, once the
# harness depends on it (its `Cargo.lock` lists `aura-db`), the whole
# harness's as well.
#
# A test check of aura-db, or of a harness crate that is it or depends
# on it directly, gets a throwaway Postgres of its own for the live suites
# (queue-postgres.sh, next to this script): `AURA_DB_TEST_URL` names it. Without Docker
# or podman they skip, with a note in the queue's result; a build needs
# no database.
#
# Run from anywhere; exits with the first failing check's status.

set -euo pipefail
# The Postgres helper sits next to this script, wherever the script is.
QUEUE_POSTGRES="$(cd "$(dirname "$0")" && pwd)/queue-postgres.sh"
cd "$(dirname "$0")/.."

GATEWAY_DIR=gateway
DB_DIR=aura-db
# Files of a project of their own, not the harness's.
OTHER_PROJECTS="^(${GATEWAY_DIR}|${DB_DIR})/"
# Harness files every crate builds with: a change checks the whole workspace.
EVERY_CRATE='^(Cargo\.toml|Cargo\.lock|rust-toolchain(\.toml)?|clippy\.toml|rustfmt\.toml|deny\.toml|\.cargo/|scripts/|workspace-hack/|\.aura/merge-queue\.toml)'
# Harness files no crate builds or tests with.
NO_CRATE='^(docs/|changelog\.d/|\.aura/plans/|\.github/|[^/]+\.md$)'
# The root package's own files; any other root file is outside every crate.
ROOT_PACKAGE='^(src/|tests/|benches/|examples/|build\.rs$)'

usage() {
    echo "usage: $0 build|test" >&2
    exit 2
}

[[ $# -eq 1 ]] || usage
case "$1" in
    build | test) check=$1 ;;
    *) usage ;;
esac

# The files the checked change brings, one per line; exits 1 when it
# can't tell (no base to compare with, or nothing changed).
changed_files() {
    local base files
    if [[ -n "${AURA_QUEUE_BASE:-}" ]]; then
        base=$AURA_QUEUE_BASE
        git rev-parse --verify --quiet "${base}^{commit}" >/dev/null || return 1
    elif git rev-parse --verify --quiet 'HEAD^2' >/dev/null; then
        base='HEAD^1'
    else
        return 1
    fi
    files=$(git diff --name-only "$base" HEAD)
    [[ -n "$files" ]] || return 1
    printf '%s\n' "$files"
}

# The harness's workspace members, one `name<TAB>folder` per line, the
# folder relative to the root (empty for the root package).
members() {
    local root line name path
    root=$(pwd -P)
    local pattern='^([^ ]+) v[^ ]+ [(](.*)[)]$'
    cargo tree --locked --workspace --depth 0 --prefix none --format '{p}' |
        while IFS= read -r line; do
            [[ "$line" =~ $pattern ]] || continue
            name=${BASH_REMATCH[1]}
            path=${BASH_REMATCH[2]}
            path=${path#"$root"}
            printf '%s\t%s\n' "$name" "${path#/}"
        done | sort -u
}

# The member whose folder holds `$1`, the deepest one, from the
# `name<TAB>folder` lines in `$2`; the root package's for none.
owner() {
    local file=$1 best='' best_len=-1 name path
    while IFS=$'\t' read -r name path; do
        if [[ -z "$path" ]]; then
            [[ $best_len -lt 0 ]] && best=$name && best_len=0
        elif [[ "$file" == "$path"/* && ${#path} -gt $best_len ]]; then
            best=$name
            best_len=${#path}
        fi
    done <<<"$2"
    printf '%s\n' "$best"
}

# The cargo arguments that pick the harness crates the change can break:
# `--workspace`, `-p` flags one per line, or nothing when it touches no
# crate.
harness_selection() {
    local files=$1
    if [[ "${AURA_QUEUE_SELECT:-1}" == 0 ]] || grep -qE "$EVERY_CRATE" <<<"$files"; then
        echo --workspace
        return
    fi
    local code
    code=$(grep -vE "$NO_CRATE" <<<"$files" || true)
    [[ -n "$code" ]] || return 0
    local list
    if ! list=$(members) || [[ -z "$list" ]]; then
        echo --workspace
        return
    fi
    local names='' file name dir
    while IFS= read -r file; do
        name=$(owner "$file" "$list")
        dir=$(awk -F'\t' -v n="$name" '$1 == n { print $2 }' <<<"$list")
        # A file of the root package's folder but none of its own files is
        # outside every crate: anything may read it.
        if [[ -z "$dir" ]] && ! grep -qE "$ROOT_PACKAGE" <<<"$file"; then
            echo --workspace
            return
        fi
        names+="$name"$'\n'
    done <<<"$code"
    local changed=()
    while IFS= read -r name; do
        [[ -n "$name" ]] && changed+=(-i "$name")
    done < <(sort -u <<<"$names")
    local dependents
    if ! dependents=$(cargo tree --locked --workspace -e normal,build,dev \
        --prefix none --format '{p}' "${changed[@]}"); then
        echo --workspace
        return
    fi
    local picked
    picked=$(awk '{ print $1 }' <<<"$dependents" |
        grep -Fxf <(cut -f1 <<<"$list") | sort -u)
    if [[ $(wc -l <<<"$picked") -ge $(wc -l <<<"$list") ]]; then
        echo --workspace
        return
    fi
    awk '{ print "-p"; print }' <<<"$picked"
}

# Of the crates `$@` picks, `-p` flags for those with doctests: a library
# whose manifest doesn't turn them off. Most crates set `doctest = false`,
# so most selections have none and `cargo test --doc` isn't run.
doctest_selection() {
    local list name dir wanted
    list=$(members) || list=''
    if [[ "$1" == --workspace ]]; then
        wanted=$(cut -f1 <<<"$list")
    else
        wanted=$(printf '%s\n' "$@" | grep -vx -- -p || true)
    fi
    while IFS=$'\t' read -r name dir; do
        [[ -n "$name" ]] || continue
        grep -qFx -- "$name" <<<"$wanted" || continue
        dir=${dir:-.}
        [[ -f "$dir/src/lib.rs" ]] || grep -q '^\[lib\]' "$dir/Cargo.toml" 2>/dev/null || continue
        grep -qE '^doctest *= *false' "$dir/Cargo.toml" 2>/dev/null && continue
        printf -- '-p\n%s\n' "$name"
    done <<<"$list"
}

# Whether cargo-nextest runs the tests.
uses_nextest() {
    [[ "${AURA_QUEUE_NEXTEST:-1}" != 0 ]] && cargo nextest --version >/dev/null 2>&1
}

# `--no-fail-fast` while the queue tests a batch, else nothing.
fail_fast() {
    if [[ "${AURA_QUEUE_BATCH:-}" == 1 ]]; then
        echo --no-fail-fast
    fi
}

# Run `$check` in the harness over the crates `$@` picks.
check_harness() {
    local all=()
    mapfile -t all < <(fail_fast)
    if [[ "$check" == build ]]; then
        run cargo build "$@"
    elif uses_nextest; then
        run cargo nextest run --no-tests=pass "${all[@]}" "$@"
        local docs
        mapfile -t docs < <(doctest_selection "$@")
        if [[ ${#docs[@]} -gt 0 ]]; then
            run cargo test --doc "${all[@]}" "${docs[@]}"
        fi
    else
        run cargo test "${all[@]}" "$@"
    fi
}

run() {
    echo "queue-check: harness: $*"
    "$@"
}

# Whether the harness depends on aura-db, so a change there can break it.
harness_uses_db() {
    [[ -f Cargo.lock ]] && grep -qx 'name = "aura-db"' Cargo.lock
}

# Whether the harness crates `$1` picks (`--workspace` or `-p` lines)
# hold aura-db or a crate that depends on it directly. A crate further up
# (the root package) reaches the database only through one of those,
# whose tests are where the live suites are: starting Postgres for it
# would start it for nearly every entry.
selection_uses_db() {
    local picked users
    if [[ "$1" == --workspace ]]; then
        picked=$(members | cut -f1) || picked=''
        if [[ -z "$picked" ]]; then
            harness_uses_db
            return
        fi
    else
        picked=$(grep -vx -- -p <<<"$1" || true)
    fi
    users=$(cargo tree --locked --workspace -e normal,build,dev -i aura-db --depth 1 \
        --prefix none --format '{p}' 2>/dev/null | awk '{ print $1 }' | sort -u) || return 1
    [[ -n "$users" ]] && grep -qFxf <(printf '%s\n' "$users") <<<"$picked"
}

# Whether this check runs tests that use aura-db.
needs_postgres() {
    [[ "$check" == test ]] || return 1
    if $db && [[ -f "$DB_DIR/Cargo.toml" ]]; then
        return 0
    fi
    $harness && [[ -n "$selection" ]] && selection_uses_db "$selection"
}

harness=false
gateway=false
db=false
if files=$(changed_files); then
    grep -qvE "$OTHER_PROJECTS" <<<"$files" && harness=true
    grep -q "^${GATEWAY_DIR}/" <<<"$files" && gateway=true
    grep -q "^${DB_DIR}/" <<<"$files" && db=true
    selection=$(harness_selection "$(grep -vE "$OTHER_PROJECTS" <<<"$files" || true)")
    if $db && harness_uses_db; then
        harness=true
        selection=--workspace
    fi
else
    harness=true
    gateway=true
    db=true
    selection=--workspace
fi

if needs_postgres && [[ -f "$QUEUE_POSTGRES" ]]; then
    # shellcheck source=scripts/queue-postgres.sh
    . "$QUEUE_POSTGRES"
    queue_postgres_start
fi

if $harness; then
    if [[ -z "$selection" ]]; then
        echo "queue-check: harness: only docs, changelog fragments or plans changed; nothing to $check"
    else
        mapfile -t picked <<<"$selection"
        check_harness "${picked[@]}"
    fi
fi

if $gateway; then
    if [[ -f "$GATEWAY_DIR/Cargo.toml" ]]; then
        all=()
        [[ "$check" == test ]] && mapfile -t all < <(fail_fast)
        echo "queue-check: gateway: cargo $check ${all[*]:+${all[*]} }--manifest-path $GATEWAY_DIR/Cargo.toml --workspace"
        cargo "$check" "${all[@]}" --manifest-path "$GATEWAY_DIR/Cargo.toml" --workspace
    else
        echo "queue-check: gateway: no ${GATEWAY_DIR}/Cargo.toml yet; skipped"
    fi
fi

if $db; then
    if [[ -f "$DB_DIR/Cargo.toml" ]]; then
        all=()
        [[ "$check" == test ]] && mapfile -t all < <(fail_fast)
        echo "queue-check: aura-db: cargo $check ${all[*]:+${all[*]} }--manifest-path $DB_DIR/Cargo.toml --workspace"
        SQLX_OFFLINE=true cargo "$check" "${all[@]}" --manifest-path "$DB_DIR/Cargo.toml" --workspace
    else
        echo "queue-check: aura-db: no ${DB_DIR}/Cargo.toml yet; skipped"
    fi
fi
