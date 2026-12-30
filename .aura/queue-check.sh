#!/usr/bin/env bash
# queue-check.sh: the merge queue's build and test, run only for what an
# entry changes.
#
# Usage: bash .aura/queue-check.sh build|test
#
# The repo holds one Cargo workspace per project under `repos/`
# (docs/monorepo.md): the harness in `repos/aura-harness`, the gateway in
# `repos/aura-gateway`, aura-db in `repos/aura-db`, zui in `repos/zui`,
# aura-api in `repos/aura-api`, the website in `repos/aura-website`. The queue checks an
# entry on its trial merge, made with `--no-ff`, so `HEAD^1` is the target
# and `HEAD^1..HEAD` is what the entry brings:
#
# - a path under a project's folder changed: that project's check runs;
# - a file at the top every project builds with changed (the queue's
#   config and scripts, the toolchain pin): every check runs;
# - any other file at the top but the docs, `.github/`, `.cursor/` and
#   the plans: the whole harness is checked, as the default;
# - HEAD is not a merge (run by hand, or a fast-forward): every check
#   runs, so the script never skips a check it can't rule out.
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
# --invert`). A script in the harness's `scripts/` belongs to the crates
# whose Rust files name it (`script_readers`): a test that runs it, a
# build script that reads it, a comment on the file it generates; one no
# crate names checks nothing. The whole workspace is checked when the
# entry changes what every crate builds with (the root manifest,
# `Cargo.lock`, the toolchain, lint and cargo config, `workspace-hack/`,
# the queue config, or a file outside every crate), when it can't tell,
# or when `cargo tree` or `git grep` fails. An entry that only changes
# docs or plans checks nothing in the harness.
#
# An entry that changes a changelog fragment (`changelog.d/`) or
# `CHANGELOG.md` of the harness, of aura-db, of zui or of
# aura-api runs the fragment check, the
# root package's `changelog_fragments` tests (`aura changelog --check` in
# a test, which reads every project's changelog), unless the crates
# picked already include the root package: a fragment without its `### `
# title fails every entry tested after it. (The gateway's checks carry
# their own fragment test.)
#
# The build check builds every target of each picked crate
# (`--all-targets`: libraries, binaries, examples, benches and its tests
# as `cargo test` builds them) in one cargo run: the tests' compile
# overlaps the rest instead of following it, and the test check finds
# everything built and only runs it. A test that doesn't compile fails
# the build check.
#
# Tests run with cargo-nextest when it is installed, doctests after them
# with `cargo test --doc`; else with `cargo test`. They stop at the first
# failing test, except while the queue tests a batch (`AURA_QUEUE_BATCH=1`):
# then every test runs (`--no-fail-fast`), so the batch's bisection sees
# each failure, not only the first.
#
# Formatting comes first. Whenever the harness is checked (crates picked),
# both the build and the test check run `cargo fmt --all -- --check` in
# the harness before anything is built. That takes seconds. The check
# fails on misformatted files the change brings: the harness `.rs` files
# it changes, or every file
# when it changes the formatter's config or toolchain or the script can't
# tell. The output ends with those files and the fix. Files the target
# already has misformatted are a `queue-check: note:`, not a failure: one
# bad file on the target would otherwise fail every unrelated entry
# (the fix that lands it changes that file, so it is checked). Without
# rustfmt the step exits 127, which the queue reads as its runner's
# trouble and holds on. The queue's diagnosis reruns of named tests skip
# it.
#
# Lints are compiled with the build: clippy's driver compiles each
# project's own crates (cargo's `build.rustc-workspace-wrapper`, given
# with `--config`, as `cargo clippy` makes it the wrapper, with `-D
# warnings` in `CLIPPY_ARGS`, as `cargo clippy -- -D warnings` hands it
# over), so every build and test here lints what it compiles, in the one
# compile that builds it, with the build's target set (`--all-targets`,
# as clippy's). Before, `cargo clippy --all-targets` ran first, a
# check-mode compile of the same crates: 96 s more for a change every
# harness crate builds on, against 7 s of lints in the build
# (repos/aura-harness/docs/merge-queue-runner.md, "Lints next").
# Dependencies are built by plain rustc, as under `cargo clippy`. Any
# warning fails the entry, the target's own included:
# with the toolchain pinned (rust-toolchain.toml), a new warning comes
# from code or from a bump of the pin, and a bump runs every check. The
# output ends with the fix. Before anything is built the script proves
# the driver denies a warning: a one-line crate with a `clippy::ptr_arg`
# finding must fail to compile. When that fails (the toolchain has no
# clippy, or a new clippy reads its arguments differently), the lints
# run as their own pass, `cargo clippy --all-targets ... -- -D
# warnings` for each project the entry gets checked, before Postgres or
# any build, which without clippy exits 127, the runner's trouble.
# The driver also compiles the queue's diagnosis reruns, which then
# find the build's artifacts (a crate built through another wrapper is
# a separate artifact to cargo); only `AURA_QUEUE_CLIPPY=0` builds
# without it.
#
# The web client's crates come after the harness's build: the build check
# lints the UI and wire types for `wasm32-unknown-unknown` (`cargo clippy
# --target wasm32-unknown-unknown -p aura-ui -p aura-ui-wire -- -D
# warnings`, libraries only) whenever the harness crates picked include
# either, so nothing native-only creeps back into them (P12, the web
# client of repos/aura-harness/docs/aura-in-the-cloud.md §6). It adds the
# target with rustup when it is missing; without it, exit 127, the
# runner's trouble.
#
# The 500-line file limit comes next, for every entry and both checks:
# `repos/aura-harness/scripts/check_file_size.sh`, which covers every
# project and takes a second. Like the format check, it fails on the
# over-limit files the change brings (every one when the script can't
# tell what changed) and notes those the target already has, so the
# change that pushes a file past the limit is the one that fails. Its
# output ends with each such file and its line count. The queue's
# diagnosis reruns skip it.
#
# The architectural invariant bands come right after it, for every entry
# and both checks: `repos/aura-harness/scripts/check_invariants.sh`
# (docs/invariants.md), which scans the harness with ripgrep in about a
# second. Before, only the GitHub `invariants.yml` workflow ran it, which
# the queue doesn't wait for. It fails on the violations in files the
# change brings, and on every violation when the change edits the script
# itself (its allowlists) or the script can't tell what changed; those
# the target already has are noted. Its output is shown, ending with the
# violations and the fix. A run that fails without naming a file (the
# script broke) fails the entry. Without ripgrep the step exits 127, the
# runner's trouble. The queue's diagnosis reruns skip it.
#
# The dependency policy follows, in the build check, when the change
# brings a harness `Cargo.toml`, `Cargo.lock`, `deny.toml` or
# `workspace-hack/` file, changes this script or its config, or the
# script can't tell what changed: in the harness, `cargo machete --skip
# workspace-hack` (no unused dependency), `cargo deny check bans licenses
# sources` (deny.toml), and `cargo hakari generate --diff`, `manage-deps
# --dry-run` and `verify` (`workspace-hack` up to date), as CI's jobs of
# the same names do. They take seconds. Before, only those GitHub jobs
# ran them, which the queue doesn't wait for, so main went red. The
# advisories stay out: a new RustSec entry is no change's fault
# (security.yml checks them). The output ends with the fix. A tool the
# runner lacks is installed first, prebuilt through cargo-binstall, in
# seconds; one that can't be installed skips the policy with a warning
# instead of holding the queue (CI's jobs still check it).
#
# Switches: `AURA_QUEUE_SELECT=0` checks the whole harness workspace;
# `AURA_QUEUE_NEXTEST=0` tests with `cargo test`; `AURA_QUEUE_FMT=0` skips
# the format check; `AURA_QUEUE_SIZE=0` skips the file-size check;
# `AURA_QUEUE_INVARIANTS=0` skips the invariant check;
# `AURA_QUEUE_POLICY=0` skips the dependency policy;
# `AURA_QUEUE_INSTALL=0` installs none of its missing tools;
# `AURA_QUEUE_CLIPPY=0` skips the lints.
#
# On a cloud runner the queue runs this script in its jail
# (repos/aura-harness/docs/merge-queue-runner.md, "Checks in the jail"):
# as the build user, on a clone of its own, with no network. The jail
# sets `AURA_QUEUE_OFFLINE=1` (and `AURA_QUEUE_INSTALL=0`,
# `AURA_QUEUE_CONTAINER=none`): nothing is installed or downloaded, the
# website's npm check and the live Postgres suites are skipped with a
# note (CI runs them), and the toolchain, its components and targets
# (rust-toolchain.toml) and every workspace's crates are there already,
# fetched by the jail before the script starts.
#
# The queue's diagnosis of a failing test (integrate/diagnose.rs) runs the
# failing tests again on the plain target, over the crates the entry's
# merge picked: it checks out the target and sets `AURA_QUEUE_TIP` to the
# merge commit, so the changed files are `AURA_QUEUE_BASE..AURA_QUEUE_TIP`
# instead of `..HEAD`, and `AURA_QUEUE_TESTS` to the failing tests' names
# (space-separated), so every project's test check runs only those,
# exactly (no doctests): the harness's, the fragment check, and the
# gateway's, aura-db's, zui's and aura-api's (`cargo test ... -- --exact
# <names>`, where a project without them runs none and passes). Before,
# only the harness's were narrowed: an entry changing a file at the top
# reran every other project's whole suite on the target, and a flaky
# aura-api test failing there read as the target failing the changelog
# test on its own.
#
# The gateway's check is skipped while `repos/aura-gateway/Cargo.toml` doesn't exist.
#
# `repos/zui/`, the UI component framework, is a project of its own too
# (its own workspace, `repos/zui/docs/design.md`), checked as aura-db is:
# a change there runs `cargo fmt --check` and its own build or test,
# skipped while `repos/zui/Cargo.toml` doesn't exist, and, once the
# harness depends on it (its `Cargo.lock` lists `zui`), the harness's
# check for the crates that depend on zui, directly or not. zui's
# `changelog.d/` and `CHANGELOG.md` run the fragment check alone.
#
# `repos/aura-api/`, the backend Aura API (docs/monorepo.md section
# 10.7c), is a project of its own too, which no other project builds
# with. It depends on aura-db by path, so a change there or to aura-db's
# code runs `cargo fmt --check` and its own build or test (under
# `SQLX_OFFLINE=true`, as aura-db's), skipped while
# `repos/aura-api/Cargo.toml` doesn't exist. It needs no Postgres. Its
# `changelog.d/` and `CHANGELOG.md` run the fragment check alone.
# `repos/aura-website/`, the aura.ai website (React and TypeScript,
# docs/monorepo.md section 10.7d), is a project of its own that no other
# project builds with, checked with npm, not cargo: a change there runs
# `npm ci`, then `npm run typecheck`, `npm run lint` and `npm run build`
# (the build check) or `npm test` (the test check), skipped while
# `repos/aura-website/package.json` doesn't exist. Without npm on the
# machine (`AURA_QUEUE_NPM` names another) the check is skipped with a
# note and left to CI's website.yml, so a runner without Node never
# holds the queue. The queue's diagnosis reruns of named Rust tests skip
# it.
#
# `aura-db/`, the Postgres data layer, is a project of its own too (its own
# workspace, docs/monorepo.md section 10.7): a change there runs its own
# check, skipped while `aura-db/Cargo.toml` doesn't exist, and, once the
# harness depends on it (its `Cargo.lock` lists `aura-db`), the harness's
# for the crates that depend on aura-db, directly or not (`cargo tree
# --invert`): no other harness crate builds with it. The whole harness is
# checked when that can't be read. aura-db's `changelog.d/` and
# `CHANGELOG.md` are no aura-db code: changing only them runs the fragment
# check alone.
#
# A test check of aura-db, of a harness crate that is it or depends on it
# directly, gets a throwaway Postgres of its own for the
# live suites
# (queue-postgres.sh, next to this script): `AURA_DB_TEST_URL` names it. Without Docker
# or podman they skip, with a note in the queue's result; a build needs
# no database.
#
# Before anything compiles, a build cache the queue names in
# `CARGO_TARGET_DIR` gets room: on a disk at least `CACHE_FULL`% full
# (85 unless `AURA_QUEUE_CACHE_FULL` says otherwise), it loses its
# incremental state, then, if the disk is still that full, everything.
# A runner's checks build all day in caches nothing else cleans, and a
# full disk fails a check linking. Without `CARGO_TARGET_DIR` (a check
# run by hand, or the pre-ship check on the agent's computer) nothing is
# deleted.
#
# Run from anywhere; exits with the first failing check's status.

set -euo pipefail
# The Postgres helper sits next to this script, wherever the script is.
QUEUE_POSTGRES="$(cd "$(dirname "$0")" && pwd)/queue-postgres.sh"
cd "$(dirname "$0")/.."

HARNESS_DIR=repos/aura-harness
GATEWAY_DIR=repos/aura-gateway
DB_DIR=repos/aura-db
ZUI_DIR=repos/zui
API_DIR=repos/aura-api
WEBSITE_DIR=repos/aura-website
# Files at the top every project builds or is checked with.
TOP_EVERY='^(\.aura/merge-queue\.toml|\.aura/queue-check\.sh|\.aura/queue-postgres\.sh|rust-toolchain(\.toml)?)$'
# Files at the top no project builds or tests with.
TOP_NO_CRATE='^(docs/|\.github/|\.cursor/|\.aura/plans/|\.aura/tasks/|\.aura/move-to-repos\.sh$|scripts/[^/]*\.sh$|README\.md$|\.gitignore$)'

# Harness files every crate builds with: a change checks the whole workspace.
EVERY_CRATE='^(Cargo\.toml|Cargo\.lock|rust-toolchain(\.toml)?|clippy\.toml|rustfmt\.toml|deny\.toml|\.cargo/|workspace-hack/|\.aura/merge-queue\.toml)'
# The harness's scripts, each read by the crates whose Rust code names it.
SCRIPTS='^scripts/'
# Harness files no crate builds or tests with.
NO_CRATE='^(docs/|changelog\.d/|\.aura/plans/|\.github/|[^/]+\.md$)'
# The root package's own files; any other root file is outside every crate.
ROOT_PACKAGE='^(src/|tests/|benches/|examples/|build\.rs$)'
# The root package, whose `it` tests hold the changelog fragment check.
ROOT_CRATE=aura
# Harness files the changelog fragment check reads.
FRAGMENT_FILES='^(changelog\.d/|CHANGELOG\.md$)'
# aura-db's files the same check reads; aura-db's own check doesn't.
DB_FRAGMENT_FILES="^${DB_DIR}/(changelog\\.d/|CHANGELOG\\.md\$)"
# zui's, likewise.
ZUI_FRAGMENT_FILES="^${ZUI_DIR}/(changelog\\.d/|CHANGELOG\\.md\$)"
# aura-api's, likewise.
API_FRAGMENT_FILES="^${API_DIR}/(changelog\\.d/|CHANGELOG\\.md\$)"
# Files that change how rustfmt formats the harness: a change to one makes
# every misformatted harness file the change's own.
FMT_CONFIG="(^|/)\\.?rustfmt\\.toml\$|^(${HARNESS_DIR}/)?rust-toolchain(\\.toml)?\$"
# Most misformatted files the format check's failure names.
FMT_LISTED=20
# The 500-line limit on every project's Rust files (.cursor/rules.md 2.5).
SIZE_CHECK=repos/aura-harness/scripts/check_file_size.sh
# The architectural invariant bands (docs/invariants.md), over the harness.
INVARIANTS_CHECK=repos/aura-harness/scripts/check_invariants.sh
# Harness files the dependency policy reads.
POLICY_FILES='(^|/)Cargo\.toml$|^Cargo\.lock$|^deny\.toml$|^workspace-hack/'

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
    local base files tip=${AURA_QUEUE_TIP:-HEAD}
    git rev-parse --verify --quiet "${tip}^{commit}" >/dev/null || return 1
    if [[ -n "${AURA_QUEUE_BASE:-}" ]]; then
        base=$AURA_QUEUE_BASE
        git rev-parse --verify --quiet "${base}^{commit}" >/dev/null || return 1
    elif git rev-parse --verify --quiet "${tip}^2" >/dev/null; then
        base="${tip}^1"
    else
        return 1
    fi
    files=$(git diff --name-only "$base" "$tip")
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

# The harness's Rust files outside `scripts/` that name one of the changed
# scripts `$1` (one per line): a test that runs it, a build script that
# reads it, or a comment on the file it generates. A file under
# `scripts/<folder>/` is named by its folder. Fails when git can't search.
script_readers() {
    local names=() file name status=0
    while IFS= read -r file; do
        name=${file#scripts/}
        names+=(-e "${name%%/*}")
    done <<<"$1"
    git grep -l -F "${names[@]}" -- '*.rs' ':!scripts/' || status=$?
    [[ $status -le 1 ]]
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
    local code scripts readers
    code=$(grep -vE "$NO_CRATE" <<<"$files" | grep -vE "$SCRIPTS" || true)
    scripts=$(grep -E "$SCRIPTS" <<<"$files" || true)
    if [[ -n "$scripts" ]]; then
        if ! readers=$(script_readers "$scripts"); then
            echo --workspace
            return
        fi
        code=$(printf '%s\n%s\n' "$code" "$readers" | grep -v '^$' | sort -u || true)
    fi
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

# Whether `$1`, a member's folder (empty for the root package), holds a
# library.
has_lib() {
    local dir=${1:-.}
    [[ -f "$dir/src/lib.rs" ]] || grep -q '^\[lib\]' "$dir/Cargo.toml" 2>/dev/null
}

# The target flags the build check passes: every target, as `cargo
# clippy --all-targets` lints them, the tests as `cargo test` builds them,
# all in one cargo run. The tests' compile then overlaps the libraries'
# and binaries' instead of following it, and the test check finds them
# built. Unlike `--lib`, `--all-targets` doesn't fail on a crate without
# a library.
BUILD_TARGETS=--all-targets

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
        has_lib "$dir" || continue
        dir=${dir:-.}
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

# How a build fails when rustc reused stale incremental state from the
# build cache: a link error on an undefined hidden symbol (seen on the
# optimized UI crates), or an internal compiler error.
STALE_INCREMENTAL='undefined hidden symbol|internal compiler error'

# Run the cargo build `$@`; when it fails as stale incremental state makes
# it fail ([`STALE_INCREMENTAL`]), drop the cache's incremental state and
# build once more. That build starts the reused crates from scratch: a
# change that really doesn't build fails it too.
cargo_build() {
    local log status=0
    log=$(mktemp)
    "$@" 2>&1 | tee "$log" || status=$?
    if ((status != 0)) && grep -qE "$STALE_INCREMENTAL" "$log"; then
        echo "queue-check: note: the build cache's incremental state was stale; built again without it"
        rm -rf "${CARGO_TARGET_DIR:-target}"/*/incremental
        status=0
        "$@" 2>&1 | tee "$log" || status=$?
    fi
    if ((status != 0)) && $lints_built && [[ "$*" != *"cargo clippy"* ]] && grep -qF "$DENIED" "$log"; then
        echo "queue-check: lints: a warning failed the build (clippy's lints and rustc's warnings are denied as \`cargo clippy -- -D warnings\` denies them): fix the warnings above (\`cargo clippy --workspace --all-targets -- -D warnings\` in the project's folder), commit and ship again"
    fi
    rm -f "$log"
    return "$status"
}

# How full the disk holding `$1` is, in percent.
disk_used() {
    df -P "$1" | awk 'NR == 2 { sub("%", "", $5); print $5 }'
}

# Room for the build in the cache `CARGO_TARGET_DIR` names: its
# incremental state, then all of it, while its disk is `CACHE_FULL`% full.
CACHE_FULL=${AURA_QUEUE_CACHE_FULL:-85}
make_room() {
    local cache=${CARGO_TARGET_DIR:-} used
    [[ -n "$cache" && -d "$cache" && ! -L "$cache" ]] || return 0
    used=$(disk_used "$cache") || return 0
    [[ "$used" =~ ^[0-9]+$ ]] && ((used >= CACHE_FULL)) || return 0
    echo "queue-check: note: the disk was ${used}% full; the build cache's incremental state was deleted"
    find "$cache" -mindepth 2 -maxdepth 3 -type d -name incremental -prune -exec rm -rf {} +
    used=$(disk_used "$cache") || return 0
    [[ "$used" =~ ^[0-9]+$ ]] && ((used >= CACHE_FULL)) || return 0
    echo "queue-check: note: the disk was still ${used}% full; the build cache was deleted, so this build starts cold"
    find "$cache" -mindepth 1 -maxdepth 1 -exec rm -rf {} +
}

# The nextest filter for exactly the tests `AURA_QUEUE_TESTS` names, as
# two lines (`-E` and the expression); nothing when it names none.
nextest_only() {
    local name names=() expr=''
    read -ra names <<<"${AURA_QUEUE_TESTS:-}"
    for name in "${names[@]}"; do
        expr+="${expr:+ or }test(=$name)"
    done
    [[ -n "$expr" ]] && printf -- '-E\n%s\n' "$expr"
    return 0
}

# The libtest arguments that run exactly the tests `AURA_QUEUE_TESTS`
# names, one per line (`--`, `--exact`, then each name); nothing when it
# names none. Every project's `cargo test` takes them, so a diagnosis
# rerun runs only those tests everywhere: a project without them runs
# none and passes, instead of running its whole suite, where a flaky
# test of its own would fail the rerun for tests nobody asked about.
only_named() {
    local names=()
    read -ra names <<<"${AURA_QUEUE_TESTS:-}"
    [[ ${#names[@]} -gt 0 ]] || return 0
    printf -- '--\n--exact\n'
    printf '%s\n' "${names[@]}"
}

# Run `$check` in the harness over the crates `$@` picks.
check_harness() {
    local all=() only=()
    mapfile -t all < <(fail_fast)
    if [[ "$check" == build ]]; then
        run cargo_build cargo build "${LINTED[@]}" "$BUILD_TARGETS" "$@"
    elif [[ -n "${AURA_QUEUE_TESTS:-}" ]]; then
        # Only the named tests, as the queue's diagnosis asks.
        if uses_nextest; then
            mapfile -t only < <(nextest_only)
            run cargo nextest run "${LINTED[@]}" --no-tests=pass "$@" "${only[@]}"
        else
            mapfile -t only < <(only_named)
            run cargo test "${LINTED[@]}" "$@" "${only[@]}"
        fi
    elif uses_nextest; then
        run cargo nextest run "${LINTED[@]}" --no-tests=pass "${all[@]}" "$@"
        local docs
        mapfile -t docs < <(doctest_selection "$@")
        if [[ ${#docs[@]} -gt 0 ]]; then
            run cargo test "${LINTED[@]}" --doc "${all[@]}" "${docs[@]}"
        fi
    else
        run cargo test "${LINTED[@]}" "${all[@]}" "$@"
    fi
}

run() {
    if [[ "$1" == cargo_build ]]; then
        echo "queue-check: harness: ${*:2}"
    else
        echo "queue-check: harness: $*"
    fi
    "$@"
}

# Whether the harness depends on the crate `$1` of another project
# (aura-db, zui), so a change there can break it.
harness_uses() {
    [[ -f "$HARNESS_DIR/Cargo.lock" ]] && grep -qx "name = \"$1\"" "$HARNESS_DIR/Cargo.lock"
}

# Whether the harness depends on aura-db.
harness_uses_db() {
    harness_uses aura-db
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

# The harness crates a change to the crate `$1` of another project
# (aura-db, zui) can break: those that depend on it, directly or not, as
# `-p` lines; `--workspace` when it can't tell or selection is off.
dependents_of() {
    if [[ "${AURA_QUEUE_SELECT:-1}" == 0 ]]; then
        echo --workspace
        return
    fi
    local list users picked
    if ! list=$(members) || [[ -z "$list" ]]; then
        echo --workspace
        return
    fi
    if ! users=$(cargo tree --locked --workspace -e normal,build,dev -i "$1" \
        --prefix none --format '{p}' 2>/dev/null); then
        echo --workspace
        return
    fi
    picked=$(awk '{ print $1 }' <<<"$users" | grep -Fxf <(cut -f1 <<<"$list") | sort -u || true)
    if [[ -z "$picked" ]]; then
        echo --workspace
        return
    fi
    awk '{ print "-p"; print }' <<<"$picked"
}

# The harness crates a change to aura-db can break.
db_dependents() {
    dependents_of aura-db
}

# Two selections (`--workspace`, `-p` lines, or nothing) as one.
union_selection() {
    if [[ "$1" == --workspace || "$2" == --workspace ]]; then
        echo --workspace
        return
    fi
    local picked
    picked=$(printf '%s\n%s\n' "$1" "$2" | grep -vx -e -p -e '' | sort -u || true)
    [[ -n "$picked" ]] || return 0
    awk '{ print "-p"; print }' <<<"$picked"
}

# Whether the entry changes a harness changelog fragment and the crates
# picked don't already test the root package, which holds the check.
needs_fragment_check() {
    $fragments || return 1
    [[ "$selection" != --workspace ]] || return 1
    ! grep -qFx -- "$ROOT_CRATE" <<<"$selection"
}

# Run `$check` for the changelog fragment check alone: build the root
# package's `it` tests, or run its `changelog_fragments` tests.
check_fragments() {
    if [[ "$check" == build ]]; then
        run cargo_build cargo build "${LINTED[@]}" -p "$ROOT_CRATE" --test it
    else
        # In a diagnosis rerun `--exact` makes the filter match nothing
        # of its own, so only the named tests run.
        local only=()
        mapfile -t only < <(only_named)
        run cargo test "${LINTED[@]}" -p "$ROOT_CRATE" --test it changelog_fragments:: "${only[@]}"
    fi
}

# Whether the harness's format check runs: the harness is checked with
# crates picked, it isn't switched off, and this isn't the queue's
# diagnosis rerunning named tests.
needs_format_check() {
    $harness && [[ -n "$selection" ]] || return 1
    [[ "${AURA_QUEUE_FMT:-1}" != 0 ]] || return 1
    [[ -z "${AURA_QUEUE_TESTS:-}" ]]
}

# The files rustfmt's `--check` output `$1` says it would change, relative
# to the harness, one per line. rustfmt names them `Diff in <path>:<line>:`
# (older builds `Diff in <path> at line <line>:`), with absolute paths.
misformatted() {
    local real logical
    real=$(pwd -P)
    logical=$(pwd)
    sed -nE 's/^Diff in (.*)( at line [0-9]+|:[0-9]+):$/\1/p' <<<"$1" |
        sed -e "s|^${real}/||" -e "s|^${logical}/||" -e 's|^\./||' | sort -u
}

# Of the misformatted files `$1`, those the change brings (`$fmt_files`:
# harness files, or `all`), one per line.
format_culprits() {
    if [[ "$fmt_files" == all ]]; then
        printf '%s\n' "$1"
        return
    fi
    grep -Fxf <(grep -E '\.rs$' <<<"$fmt_files" || true) <<<"$1" || true
}

# Say why the format check failed on `$1`, the change's misformatted
# files, in the last lines of the output, which the queue quotes.
format_failure() {
    local count
    count=$(wc -l <<<"$1")
    echo "queue-check: harness: formatting check failed: rustfmt would change ${count} file(s) this change brings:"
    head -n "$FMT_LISTED" <<<"$1" | sed "s|^|  ${HARNESS_DIR}/|"
    if ((count > FMT_LISTED)); then
        echo "  ... and $((count - FMT_LISTED)) more"
    fi
    echo "queue-check: harness: run \`cargo fmt --all\` in ${HARNESS_DIR}, commit and ship again"
}

# Keep the raw snapshot for byte-for-byte comparison, including the line ending.
format_snapshot() {
    local fingerprint
    "$1/format_inputs" >"$2" || return 1
    fingerprint=$(<"$2") || return 1
    [[ "$fingerprint" =~ ^[0123456789abcdef]{64}$ ]] || return 1
    printf '%s\n' "$fingerprint" | cmp -s - "$2" || printf '%s' "$fingerprint" | cmp -s - "$2"
}

# The format check: `cargo fmt --all -- --check` over the whole harness,
# before anything is built. Fails on the misformatted files the change
# brings; notes those the target already has. A failure that names no
# file (a file rustfmt can't parse) is noted and left to the build, whose
# error says more. Without rustfmt: exit 127, the runner's trouble.
check_format() {
    if ! cargo fmt --version >/dev/null 2>&1; then
        echo "queue-check: harness: rustfmt is not installed, so the format check can't run"
        echo "queue-check: harness: install it with \`rustup component add rustfmt\` (rust-toolchain.toml lists it)"
        return 127
    fi
    local scratch=${AURA_SEEDED_CHECK_DIR:-} os hub dir record save=false claimed=false
    if [[ "$scratch" == /* && -n "${AURA_QUEUE_BASE:-}" ]] &&
        os=$(uname -s) && [[ "$os" == Linux ]] &&
        hub=$(git rev-parse --verify --quiet refs/aura/hub-head) &&
        [[ "$hub" == "$AURA_QUEUE_BASE" ]] &&
        dir=$(mktemp -d "$scratch/format.XXXXXXXX"); then
        record=$scratch/format.clean
        # Claim the previous result before probing, even if compilation fails.
        if [[ -f "$record" && ! -L "$record" ]]; then
            mv -T -- "$record" "$dir/previous" && claimed=true
        fi
        if rustc --edition 2021 ../../.aura/format_inputs.rs -o "$dir/format_inputs" &&
            format_snapshot "$dir" "$dir/before"; then
            if [[ "$check" == build ]]; then
                save=true
            elif $claimed && cmp -s "$dir/previous" "$dir/before"; then
                echo "queue-check: harness: fmt cache hit; reusing clean build check"
                return 0
            fi
        fi
    fi
    echo "queue-check: harness: cargo fmt --all -- --check"
    local out status=0 off ours theirs
    if $save; then
        out=$(cargo fmt --all -- --check --color never --verbose 2>&1) || status=$?
        if ((status != 0)); then
            out=$(sed '/^Formatting \//d; /^Spent /d' <<<"$out")
        elif printf '%s\n' "$out" | "$dir/format_inputs" --verify-paths &&
            format_snapshot "$dir" "$dir/after" && cmp -s "$dir/before" "$dir/after"; then
            mv -T -- "$dir/before" "$record" || true
        fi
    else
        out=$(cargo fmt --all -- --check --color never 2>&1) || status=$?
    fi
    ((status != 0)) || return 0
    off=$(misformatted "$out")
    if [[ -z "$off" ]]; then
        tail -n 20 <<<"$out"
        echo "queue-check: note: fmt: rustfmt failed without naming a misformatted file; the build decides"
        return 0
    fi
    ours=$(format_culprits "$off")
    if [[ -n "$ours" ]]; then
        printf '%s\n' "$out"
        format_failure "$ours"
        return 1
    fi
    theirs=$(head -n 5 <<<"$off" | sed "s|^|${HARNESS_DIR}/|" | paste -sd ' ' -)
    echo "queue-check: note: fmt: the target already has $(wc -l <<<"$off") misformatted file(s) this change doesn't touch: ${theirs}"
}

# Whether the file-size check runs: it isn't switched off, and this isn't
# the queue's diagnosis rerunning named tests. It runs for every entry,
# whichever projects it changes: the limit covers them all.
needs_size_check() {
    [[ "${AURA_QUEUE_SIZE:-1}" != 0 ]] || return 1
    [[ -z "${AURA_QUEUE_TESTS:-}" ]]
}

# The size check: no Rust file over 500 lines ($SIZE_CHECK, which CI runs
# too). Fails on the over-limit files the change brings (`$size_files`,
# or all of them when it can't tell); notes those the target already
# has. A failure that names no file is noted and left to CI.
check_size() {
    if [[ ! -f "$SIZE_CHECK" ]]; then
        echo "queue-check: note: size: no ${SIZE_CHECK}; skipped"
        return 0
    fi
    echo "queue-check: bash ${SIZE_CHECK}"
    local out status=0 over ours theirs
    out=$(bash "$SIZE_CHECK" 2>&1) || status=$?
    ((status != 0)) || return 0
    over=$(sed -nE 's/^::error file=([^:]+)::.* has ([0-9]+) lines .*$/\1\t\2/p' <<<"$out")
    if [[ -z "$over" ]]; then
        tail -n 20 <<<"$out"
        echo "queue-check: note: size: the file size check failed without naming a file; CI decides"
        return 0
    fi
    if [[ "$size_files" == all ]]; then
        ours=$over
    else
        ours=$(awk -F'\t' 'NR == FNR { brought[$0] = 1; next } $1 in brought' \
            <(printf '%s\n' "$size_files") <(printf '%s\n' "$over"))
    fi
    if [[ -n "$ours" ]]; then
        echo "queue-check: size: file size check failed: $(wc -l <<<"$ours") file(s) this change brings are over 500 lines:"
        awk -F'\t' '{ print "  " $1 " (" $2 " lines)" }' <<<"$ours"
        echo "queue-check: size: split each into submodules (foo/mod.rs or foo.rs plus foo/, one file per concern), commit and ship again"
        return 1
    fi
    theirs=$(head -n 5 <<<"$over" | cut -f1 | paste -sd ' ' -)
    echo "queue-check: note: size: the target already has $(wc -l <<<"$over") file(s) over 500 lines this change doesn't touch: ${theirs}"
}

# Whether the invariant check runs: it isn't switched off, and this isn't
# the queue's diagnosis rerunning named tests. It runs for every entry:
# a harness file it scans can change through any project's entry (a
# batch, a top-level file), and it takes a second.
needs_invariants_check() {
    [[ "${AURA_QUEUE_INVARIANTS:-1}" != 0 ]] || return 1
    [[ -z "${AURA_QUEUE_TESTS:-}" ]]
}

# Of the `::error file=` lines `$1` of the invariant check, those naming a
# file the change brings (`$invariant_files`: harness files, or `all`).
# The script names a file relative to the harness, maybe after `./`, and
# follows it with `:` (`:line:match` or `::message`).
invariant_culprits() {
    if [[ "$invariant_files" == all ]]; then
        printf '%s\n' "$1"
        return
    fi
    awk 'NR == FNR { brought[$0] = 1; next }
        {
            path = $0
            sub(/^::error file=/, "", path)
            sub(/^\.\//, "", path)
            sub(/:.*$/, "", path)
            if (path in brought) print
        }' <(printf '%s\n' "$invariant_files") <(printf '%s\n' "$1")
}

# The invariant check ($INVARIANTS_CHECK, which CI runs too). Fails on the
# violations in files the change brings; notes those the target already
# has. A failure that names no file means the script itself broke: its
# output is shown and the entry fails. Without ripgrep: exit 127, the
# runner's trouble.
check_invariants() {
    if [[ ! -f "$INVARIANTS_CHECK" ]]; then
        echo "queue-check: note: invariants: no ${INVARIANTS_CHECK}; skipped"
        return 0
    fi
    if ! command -v rg >/dev/null 2>&1; then
        echo "queue-check: invariants: ripgrep (rg) is not installed, so the invariant check can't run"
        echo "queue-check: invariants: install ripgrep on the queue's machine"
        return 127
    fi
    echo "queue-check: bash ${INVARIANTS_CHECK}"
    local out status=0 errors ours theirs
    out=$(bash "$INVARIANTS_CHECK" 2>&1) || status=$?
    ((status != 0)) || return 0
    errors=$(grep '^::error file=' <<<"$out" || true)
    if [[ -z "$errors" ]]; then
        tail -n 20 <<<"$out"
        echo "queue-check: invariants: ${INVARIANTS_CHECK} failed (exit ${status}) without naming a violation; fix the script or what it reads, commit and ship again"
        return 1
    fi
    ours=$(invariant_culprits "$errors")
    if [[ -n "$ours" ]]; then
        printf '%s\n' "$out"
        echo "queue-check: invariants: invariant check failed: $(wc -l <<<"$ours") violation(s) in harness files this change brings:"
        # `  path[:line]: Invariant <band> violation (<what>)`; a line the
        # pattern doesn't fit is printed whole.
        sed -E 's/^::error file=(\.\/)?([^:]+)(:[0-9]+)?.*::(Invariant [^ ]+ violation \(([^()]|\([^()]*\))*\)): .*$/  \2\3: \4/' <<<"$ours"
        echo "queue-check: invariants: route the call through its declared seam, or, for a sanctioned new call site, add it to the band's allowlist in ${INVARIANTS_CHECK} and docs/invariants.md together; commit and ship again"
        return 1
    fi
    theirs=$(sed -E 's/^::error file=(\.\/)?([^:]+):.*$/\2/' <<<"$errors" | sort -u | head -n 5 | paste -sd ' ' -)
    echo "queue-check: note: invariants: the target already has $(wc -l <<<"$errors") invariant violation(s) in files this change doesn't touch: ${theirs}"
}

# Whether the dependency policy runs: the change brings a file it reads
# (`$policy`), this is the build check, it isn't switched off, and this
# isn't the queue's diagnosis rerunning named tests.
needs_policy_check() {
    $policy && [[ "$check" == build ]] || return 1
    [[ "${AURA_QUEUE_POLICY:-1}" != 0 ]] || return 1
    [[ -z "${AURA_QUEUE_TESTS:-}" ]]
}

# One step of the dependency policy: the command `$2...`, run in the
# harness; on a failure the output ends with the fix `$1`.
policy_step() {
    local fix=$1 status=0
    shift
    echo "queue-check: policy: $*"
    "$@" || status=$?
    ((status != 0)) || return 0
    echo "queue-check: policy: \`$*\` failed: ${fix}, commit and ship again"
    return "$status"
}

# The policy tools `cargo` doesn't answer for, one `cargo-<tool>` a line.
missing_policy_tools() {
    local tool
    for tool in machete deny hakari; do
        cargo "$tool" --version >/dev/null 2>&1 || echo "cargo-$tool"
    done
}

# Install the tools `$@` (`cargo-<tool>`) into cargo's own `bin`, where
# `cargo <tool>` finds them, as the hub does when it makes or wakes the
# runner (queue_runner/tools.rs): their prebuilt releases through
# cargo-binstall, fetched first when cargo doesn't have it. Prebuilt
# only, never a compile, within `AURA_QUEUE_INSTALL_TIMEOUT` seconds
# (default 300); it takes seconds. `AURA_QUEUE_INSTALL=0` installs
# nothing.
install_policy_tools() {
    [[ "${AURA_QUEUE_INSTALL:-1}" != 0 ]] || return 1
    local bin="${CARGO_HOME:-$HOME/.cargo}/bin" limit="${AURA_QUEUE_INSTALL_TIMEOUT:-300}"
    local binstall=(cargo binstall)
    echo "queue-check: policy: installing $* (prebuilt, through cargo-binstall)"
    mkdir -p "$bin" || return 1
    if ! cargo binstall -V >/dev/null 2>&1; then
        local url="https://github.com/cargo-bins/cargo-binstall/releases/latest/download/cargo-binstall-$(uname -m)-unknown-linux-musl.tgz"
        timeout "$limit" curl -fsSL "$url" | tar zxf - -C "$bin" || return 1
        binstall=("$bin/cargo-binstall")
    fi
    timeout "$limit" "${binstall[@]}" --no-confirm --locked --disable-telemetry \
        --disable-strategies compile --install-path "$bin" "$@"
}

# The dependency policy, in the harness: unused dependencies, deny.toml's
# bans, licenses and sources, and `workspace-hack` up to date. A tool the
# runner lacks is installed first; one that can't be is a warning and the
# policy is skipped, so a runner without the tools never holds the queue
# (GitHub CI's deny, machete and hakari jobs still check every PR).
check_policy() {
    local missing=()
    mapfile -t missing < <(missing_policy_tools)
    if ((${#missing[@]} > 0)); then
        install_policy_tools "${missing[@]}" || true
        mapfile -t missing < <(missing_policy_tools)
    fi
    if ((${#missing[@]} > 0)); then
        echo "queue-check: policy: warning: ${missing[*]} not installed and couldn't be installed, so the dependency policy is skipped; GitHub CI's jobs still check it"
        echo "queue-check: policy: install with \`cargo binstall --locked ${missing[*]}\` (or \`cargo install --locked ${missing[*]}\`) on the queue's machine"
        return 0
    fi
    local hakari="run \`cargo hakari generate && cargo hakari manage-deps\` in ${HARNESS_DIR}"
    policy_step "remove the dependencies it names from their Cargo.toml" \
        cargo machete --skip workspace-hack || return
    policy_step "change the dependency it names, or deny.toml if the policy should allow it" \
        cargo deny check bans licenses sources || return
    policy_step "$hakari" cargo hakari generate --diff || return
    policy_step "$hakari" cargo hakari manage-deps --dry-run || return
    policy_step "$hakari" cargo hakari verify
}

# Whether the lints run: they aren't switched off, and this isn't the
# queue's diagnosis rerunning named tests.
needs_clippy() {
    [[ "${AURA_QUEUE_CLIPPY:-1}" != 0 ]] || return 1
    [[ -z "${AURA_QUEUE_TESTS:-}" ]]
}

# The lint step of the project `$1` in the folder `$2`: the command `$3...`
# (`cargo clippy` and its flags, maybe after `env`) with `-- -D warnings`,
# through `cargo_build`, so stale incremental state gets the build's one
# retry. On a warning the output ends with the fix. Without clippy: exit
# 127, the runner's trouble.
clippy_gate() {
    local name=$1 dir=$2 status=0
    shift 2
    if ! cargo clippy --version >/dev/null 2>&1; then
        echo "queue-check: ${name}: clippy is not installed, so the lint check can't run"
        echo "queue-check: ${name}: install it with \`rustup component add clippy\` (rust-toolchain.toml lists it)"
        return 127
    fi
    echo "queue-check: ${name}: $* -- -D warnings"
    cargo_build "$@" -- -D warnings || status=$?
    ((status != 0)) || return 0
    echo "queue-check: ${name}: clippy failed: fix the warnings above (\`cargo clippy --workspace --all-targets -- -D warnings\` in ${dir}), commit and ship again"
    return "$status"
}

# The lints of every project this check covers, as a pass of their own,
# before Postgres or a build: when they can't be compiled with the build.
check_lints() {
    if $harness && [[ -n "$selection" ]]; then
        local picked
        mapfile -t picked <<<"$selection"
        (cd "$HARNESS_DIR" && clippy_gate harness "$HARNESS_DIR" cargo clippy --all-targets "${picked[@]}")
    fi
    if $gateway && [[ -f "$GATEWAY_DIR/Cargo.toml" ]]; then
        clippy_gate gateway "$GATEWAY_DIR" cargo clippy --all-targets --manifest-path "$GATEWAY_DIR/Cargo.toml" --workspace
    fi
    if $db && [[ -f "$DB_DIR/Cargo.toml" ]]; then
        clippy_gate aura-db "$DB_DIR" env SQLX_OFFLINE=true cargo clippy --all-targets --manifest-path "$DB_DIR/Cargo.toml" --workspace
    fi
    if $zui && [[ -f "$ZUI_DIR/Cargo.toml" ]]; then
        clippy_gate zui "$ZUI_DIR" cargo clippy --all-targets --manifest-path "$ZUI_DIR/Cargo.toml" --workspace
    fi
    if $api && [[ -f "$API_DIR/Cargo.toml" ]]; then
        clippy_gate aura-api "$API_DIR" env SQLX_OFFLINE=true cargo clippy --all-targets --manifest-path "$API_DIR/Cargo.toml" --workspace
    fi
}

# `-D warnings` as `cargo clippy -- -D warnings` hands it to clippy's
# driver: its arguments, each ended by this separator, in `CLIPPY_ARGS`.
LINT_ARGS='-D__CLIPPY_HACKERY__warnings__CLIPPY_HACKERY__'
# What rustc says of a warning `-D warnings` turned into an error.
DENIED='implied by `-D warnings`'

# Clippy's driver of the toolchain cargo builds with from here (every
# project builds with the top's rust-toolchain.toml); fails when the
# toolchain has none.
clippy_driver() {
    local sysroot
    sysroot=$(rustc --print sysroot 2>/dev/null) || return 1
    [[ -x "$sysroot/bin/clippy-driver" ]] || return 1
    printf '%s\n' "$sysroot/bin/clippy-driver"
}

# Whether the driver `$1`, given `LINT_ARGS`, denies a warning: a
# one-line crate with a `clippy::ptr_arg` finding must fail to compile,
# naming the lint. A clippy that read its arguments some other way would
# otherwise let every warning through without a word.
denies_warnings() {
    local dir out status=0
    dir=$(mktemp -d) || return 1
    printf 'pub fn probe(v: &Vec<u8>) -> usize { v.len() }\n' >"$dir/probe.rs"
    out=$(CLIPPY_ARGS=$LINT_ARGS "$1" --edition 2021 --crate-type lib --emit metadata \
        --out-dir "$dir" "$dir/probe.rs" 2>&1) || status=$?
    rm -rf "$dir"
    ((status != 0)) && grep -qF 'clippy::ptr_arg' <<<"$out"
}

# Compile the lints with the build: `LINTED` becomes the cargo flag that
# makes clippy's driver each project's `rustc-workspace-wrapper`, as
# `cargo clippy` makes it, and `CLIPPY_ARGS` is exported as `cargo
# clippy -- -D warnings` sets it, so every cargo build and test given
# `LINTED` compiles each project's own crates through clippy with `-D
# warnings`. A flag, not `RUSTC_WORKSPACE_WRAPPER`: the tests would
# inherit that variable, and a test's own cargo would lint its scratch
# crates (`CLIPPY_ARGS` reaches only clippy's driver). Fails, setting
# nothing, while the lints are switched off or the driver is missing or
# lets the probe's warning through; the lints then run as a pass of
# their own.
lint_in_build() {
    [[ "${AURA_QUEUE_CLIPPY:-1}" != 0 ]] || return 1
    local driver
    driver=$(clippy_driver) || return 1
    denies_warnings "$driver" || return 1
    LINTED=(--config "build.rustc-workspace-wrapper=\"$driver\"")
    export CLIPPY_ARGS=$LINT_ARGS
}

# The harness crates the web client builds for wasm32 (P12).
WASM_TARGET=wasm32-unknown-unknown
WASM_CRATES=(aura-ui aura-ui-wire)

# Whether the build check lints the web client's crates for wasm32: the
# harness crates picked (`--workspace` or `-p` lines) include one.
needs_wasm_check() {
    [[ "$check" == build ]] && $harness && [[ -n "$selection" ]] || return 1
    [[ "$selection" == --workspace ]] && return 0
    local name
    for name in "${WASM_CRATES[@]}"; do
        grep -qFx -- "$name" <<<"$selection" && return 0
    done
    return 1
}

# Lint the web client's crates for wasm32 in the harness, adding the
# target first when it is missing. Without it: exit 127, the runner's
# trouble.
check_wasm() {
    if ! rustup target list --installed 2>/dev/null | grep -qx "$WASM_TARGET"; then
        echo "queue-check: harness: rustup target add $WASM_TARGET"
        if ! rustup target add "$WASM_TARGET"; then
            echo "queue-check: harness: the $WASM_TARGET target is missing and rustup couldn't add it"
            return 127
        fi
    fi
    local picked=() name status=0
    for name in "${WASM_CRATES[@]}"; do
        picked+=(-p "$name")
    done
    clippy_gate harness "$HARNESS_DIR" cargo clippy --target "$WASM_TARGET" "${picked[@]}" || status=$?
    ((status != 0)) || return 0
    echo "queue-check: harness: ${WASM_CRATES[*]} must build for $WASM_TARGET (the web client): keep native-only code and dependencies behind \`cfg(not(target_arch = \"wasm32\"))\`"
    return "$status"
}

# Whether this check runs tests that use a live Postgres: aura-db's, its
# harness users'.
needs_postgres() {
    [[ "$check" == test ]] || return 1
    if $db && [[ -f "$DB_DIR/Cargo.toml" ]]; then
        return 0
    fi
    $harness && [[ -n "$selection" ]] && (cd "$HARNESS_DIR" && selection_uses_db "$selection")
}

# The website's check: npm, not cargo. Skipped with a note while the
# project or npm is missing, and in the queue's diagnosis reruns.
check_website() {
    local npm=${AURA_QUEUE_NPM:-npm}
    if [[ -n "${AURA_QUEUE_TESTS:-}" ]]; then
        return 0
    fi
    if [[ ! -f "$WEBSITE_DIR/package.json" ]]; then
        echo "queue-check: website: no ${WEBSITE_DIR}/package.json yet; skipped"
        return 0
    fi
    if [[ "${AURA_QUEUE_OFFLINE:-}" == 1 ]]; then
        echo "queue-check: note: website: the queue's checks run without network, so npm ci can't; skipped, CI's website.yml checks it"
        return 0
    fi
    if ! command -v "$npm" >/dev/null 2>&1; then
        echo "queue-check: note: website: no npm on this machine; skipped, CI's website.yml checks it"
        return 0
    fi
    local steps=(typecheck lint build)
    [[ "$check" == test ]] && steps=(test)
    echo "queue-check: website: npm ci, then npm run ${steps[*]} in $WEBSITE_DIR"
    (
        cd "$WEBSITE_DIR"
        "$npm" ci --no-audit --no-fund --loglevel=error
        for step in "${steps[@]}"; do
            "$npm" run "$step"
        done
    )
}

harness=false
gateway=false
db=false
zui=false
api=false
website=false
fragments=false
# Whether clippy's driver compiles the lints with the build (`lint_in_build`),
# and the cargo flags that make it.
lints_built=false
LINTED=()
# Whether the change brings a file the dependency policy reads.
policy=true
# The harness files the change brings, for the format check; `all` when
# it can't tell or changes how rustfmt formats.
fmt_files=all
# The files the change brings, relative to the top, for the size check;
# `all` when it can't tell.
size_files=all
# The harness files the change brings, relative to the harness, for the
# invariant check; `all` when it can't tell or changes the check itself.
invariant_files=all
if files=$(changed_files); then
    size_files=$files
    grep -q "^${GATEWAY_DIR}/" <<<"$files" && gateway=true
    # aura-db's changelog is read by the fragment check alone, not by
    # any aura-db crate.
    db_code=$(grep "^${DB_DIR}/" <<<"$files" | grep -vE "$DB_FRAGMENT_FILES" || true)
    [[ -n "$db_code" ]] && db=true
    # aura-api builds with aura-db by path: aura-db's code is its too.
    [[ -n "$db_code" ]] && api=true
    grep -qE "$DB_FRAGMENT_FILES" <<<"$files" && fragments=true
    # zui's changelog, likewise.
    zui_code=$(grep "^${ZUI_DIR}/" <<<"$files" | grep -vE "$ZUI_FRAGMENT_FILES" || true)
    [[ -n "$zui_code" ]] && zui=true
    grep -qE "$ZUI_FRAGMENT_FILES" <<<"$files" && fragments=true
    # aura-api's, likewise.
    api_code=$(grep "^${API_DIR}/" <<<"$files" | grep -vE "$API_FRAGMENT_FILES" || true)
    [[ -n "$api_code" ]] && api=true
    grep -qE "$API_FRAGMENT_FILES" <<<"$files" && fragments=true
    # The website: no changelog of its own, built with npm.
    grep -q "^${WEBSITE_DIR}/" <<<"$files" && website=true
    # The harness's files relative to its own root, as its checks see them.
    harness_files=$(sed -n "s|^${HARNESS_DIR}/||p" <<<"$files")
    grep -qE "$FMT_CONFIG" <<<"$files" || fmt_files=$harness_files
    grep -qFx "$INVARIANTS_CHECK" <<<"$files" || invariant_files=$harness_files
    grep -qE "$FRAGMENT_FILES" <<<"$harness_files" && fragments=true
    grep -qE "$POLICY_FILES" <<<"$harness_files" || policy=false
    top_files=$(grep -v '^repos/' <<<"$files" || true)
    top_code=$(grep -vE "$TOP_NO_CRATE" <<<"$top_files" | grep -v '^$' || true)
    selection=''
    if grep -qE "$TOP_EVERY" <<<"$top_files"; then
        harness=true
        policy=true
        gateway=true
        db=true
        zui=true
        api=true
        website=true
        selection=--workspace
    elif [[ -n "$top_code" ]]; then
        harness=true
        selection=--workspace
    elif [[ -n "$harness_files" ]] || [[ -n "$top_files" ]]; then
        harness=true
        selection=$(cd "$HARNESS_DIR" && harness_selection "$harness_files")
    fi
    if $db && harness_uses_db; then
        harness=true
        db_users=$(cd "$HARNESS_DIR" && db_dependents)
        selection=$(union_selection "$selection" "$db_users")
    fi
    if $zui && harness_uses zui; then
        harness=true
        zui_users=$(cd "$HARNESS_DIR" && dependents_of zui)
        selection=$(union_selection "$selection" "$zui_users")
    fi
    # The fragment check lives in the harness, whichever project's
    # fragment changed.
    if $fragments; then
        harness=true
    fi
else
    harness=true
    gateway=true
    db=true
    zui=true
    api=true
    website=true
    selection=--workspace
fi

# Formatting first: it fails in seconds, before Postgres or a build.
if needs_format_check; then
    (cd "$HARNESS_DIR" && check_format)
fi

# The file-size limit next: a second at most.
if needs_size_check; then
    check_size
fi

# The invariant bands next: a second too, before any compile.
if needs_invariants_check; then
    check_invariants
fi

# The dependency policy next: seconds, before any compile.
if needs_policy_check; then
    (cd "$HARNESS_DIR" && check_policy)
fi

# Room on the disk before the first compile.
make_room

# Lints next: compiled with the build when clippy's driver can be, else
# a check-mode compile of their own, before Postgres or any build.
if lint_in_build; then
    lints_built=true
    if needs_clippy; then
        echo "queue-check: lints: compiled with the build: clippy's driver builds each project's own crates with -D warnings (${LINTED[*]})"
    fi
elif needs_clippy; then
    check_lints
fi

if needs_postgres && [[ -f "$QUEUE_POSTGRES" ]]; then
    # shellcheck source=queue-postgres.sh
    . "$QUEUE_POSTGRES"
    queue_postgres_start
fi

if $harness; then
    if [[ -n "$selection" ]]; then
        mapfile -t picked <<<"$selection"
        (cd "$HARNESS_DIR" && check_harness "${picked[@]}")
    fi
    if needs_wasm_check; then
        (cd "$HARNESS_DIR" && check_wasm)
    fi
    if needs_fragment_check; then
        (cd "$HARNESS_DIR" && check_fragments)
    elif [[ -z "$selection" ]]; then
        echo "queue-check: harness: only docs or plans changed; nothing to $check"
    fi
fi

# The other projects' test checks run only the named tests in a diagnosis
# rerun, as the harness's do (`only_named`).
named=()
[[ "$check" == test ]] && mapfile -t named < <(only_named)

if $gateway; then
    if [[ -f "$GATEWAY_DIR/Cargo.toml" ]]; then
        all=()
        [[ "$check" == test ]] && mapfile -t all < <(fail_fast)
        [[ "$check" == build ]] && all=("$BUILD_TARGETS")
        all+=("${LINTED[@]}")
        echo "queue-check: gateway: cargo $check ${all[*]:+${all[*]} }--manifest-path $GATEWAY_DIR/Cargo.toml --workspace${named[*]:+ ${named[*]}}"
        if [[ "$check" == build ]]; then
            cargo_build cargo build "${all[@]}" --manifest-path "$GATEWAY_DIR/Cargo.toml" --workspace
        else
            cargo test "${all[@]}" --manifest-path "$GATEWAY_DIR/Cargo.toml" --workspace "${named[@]}"
        fi
    else
        echo "queue-check: gateway: no ${GATEWAY_DIR}/Cargo.toml yet; skipped"
    fi
fi

if $db; then
    if [[ -f "$DB_DIR/Cargo.toml" ]]; then
        all=()
        [[ "$check" == test ]] && mapfile -t all < <(fail_fast)
        [[ "$check" == build ]] && all=("$BUILD_TARGETS")
        all+=("${LINTED[@]}")
        echo "queue-check: aura-db: cargo $check ${all[*]:+${all[*]} }--manifest-path $DB_DIR/Cargo.toml --workspace${named[*]:+ ${named[*]}}"
        if [[ "$check" == build ]]; then
            cargo_build env SQLX_OFFLINE=true cargo build "${all[@]}" --manifest-path "$DB_DIR/Cargo.toml" --workspace
        else
            SQLX_OFFLINE=true cargo test "${all[@]}" --manifest-path "$DB_DIR/Cargo.toml" --workspace "${named[@]}"
        fi
    else
        echo "queue-check: aura-db: no ${DB_DIR}/Cargo.toml yet; skipped"
    fi
fi

if $zui; then
    if [[ -f "$ZUI_DIR/Cargo.toml" ]]; then
        if [[ "${AURA_QUEUE_FMT:-1}" != 0 && -z "${AURA_QUEUE_TESTS:-}" ]]; then
            echo "queue-check: zui: cargo fmt --all --manifest-path $ZUI_DIR/Cargo.toml -- --check"
            cargo fmt --all --manifest-path "$ZUI_DIR/Cargo.toml" -- --check
        fi
        all=()
        [[ "$check" == test ]] && mapfile -t all < <(fail_fast)
        [[ "$check" == build ]] && all=("$BUILD_TARGETS")
        all+=("${LINTED[@]}")
        echo "queue-check: zui: cargo $check ${all[*]:+${all[*]} }--manifest-path $ZUI_DIR/Cargo.toml --workspace${named[*]:+ ${named[*]}}"
        if [[ "$check" == build ]]; then
            cargo_build cargo build "${all[@]}" --manifest-path "$ZUI_DIR/Cargo.toml" --workspace
        else
            cargo test "${all[@]}" --manifest-path "$ZUI_DIR/Cargo.toml" --workspace "${named[@]}"
        fi
    else
        echo "queue-check: zui: no ${ZUI_DIR}/Cargo.toml yet; skipped"
    fi
fi

if $api; then
    if [[ -f "$API_DIR/Cargo.toml" ]]; then
        if [[ "${AURA_QUEUE_FMT:-1}" != 0 && -z "${AURA_QUEUE_TESTS:-}" ]]; then
            echo "queue-check: aura-api: cargo fmt --all --manifest-path $API_DIR/Cargo.toml -- --check"
            cargo fmt --all --manifest-path "$API_DIR/Cargo.toml" -- --check
        fi
        all=()
        [[ "$check" == test ]] && mapfile -t all < <(fail_fast)
        [[ "$check" == build ]] && all=("$BUILD_TARGETS")
        all+=("${LINTED[@]}")
        echo "queue-check: aura-api: cargo $check ${all[*]:+${all[*]} }--manifest-path $API_DIR/Cargo.toml --workspace${named[*]:+ ${named[*]}}"
        if [[ "$check" == build ]]; then
            cargo_build env SQLX_OFFLINE=true cargo build "${all[@]}" --manifest-path "$API_DIR/Cargo.toml" --workspace
        else
            SQLX_OFFLINE=true cargo test "${all[@]}" --manifest-path "$API_DIR/Cargo.toml" --workspace "${named[@]}"
        fi
    else
        echo "queue-check: aura-api: no ${API_DIR}/Cargo.toml yet; skipped"
    fi
fi

if $website; then
    check_website
fi
