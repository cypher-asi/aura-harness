#!/usr/bin/env bash
# The `repos/` move's first commit: only `git mv`s, no content change, so
# every file is a 100% rename that `git log --follow` and `blame` follow
# (docs/monorepo.md, section 10.5). Re-run on a fresh `main` at the
# cut-over; it refuses to run twice.
#
# After it: repos/aura-harness (everything that was at the top but what
# stays there), repos/aura-gateway (was gateway/), repos/aura-db (was
# aura-db/), and at the top only .aura/, .github/, .cursor/, .gitignore,
# rust-toolchain.toml, README.md (the harness's moves; a new one comes in
# the next commit) and docs/ (all but the company-wide docs move).

set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

if [[ -d repos ]]; then
    echo "move-to-repos: repos/ exists already; nothing to do" >&2
    exit 1
fi
if [[ -n "$(git status --porcelain --untracked-files=no)" ]]; then
    echo "move-to-repos: commit or stash your changes first" >&2
    exit 1
fi

# What stays at the top: the git and agent folders, the toolchain pin and
# the company-wide docs (handled below).
STAY='^(\.git|\.aura|\.github|\.cursor|\.gitignore|rust-toolchain\.toml|docs|repos|gateway|aura-db)$'
# The company-wide docs; every other doc is the harness's.
DOCS_STAY='^(monorepo\.md|software-factory\.md)$'

mkdir -p repos/aura-harness/docs

git mv gateway repos/aura-gateway
if [[ -d aura-db ]]; then
    git mv aura-db repos/aura-db
fi

for path in $(git ls-tree --name-only HEAD); do
    [[ "$path" =~ $STAY ]] && continue
    git mv "$path" "repos/aura-harness/$path"
done

# aura-db's crate leaves the harness's workspace for its own project
# (docs/monorepo.md 10.7): the crate, its migrations and dev setup with it.
if [[ -d repos/aura-harness/crates/store/aura-db ]]; then
    mkdir -p repos/aura-db/crates
    git mv repos/aura-harness/crates/store/aura-db repos/aura-db/crates/aura-db
fi

for doc in $(git ls-tree --name-only HEAD docs/); do
    name=${doc#docs/}
    [[ "$name" =~ $DOCS_STAY ]] && continue
    git mv "$doc" "repos/aura-harness/docs/$name"
done

echo "move-to-repos: moved; commit with \`git commit -m 'Move to repos/ (renames only)'\`"
