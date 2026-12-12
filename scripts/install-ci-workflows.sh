#!/usr/bin/env bash
# install-ci-workflows.sh: install the ready CI workflows with one command.
#
# Usage: bash scripts/install-ci-workflows.sh [--yes] [--no-pr]
#            [--base main] [--branch install-ci-workflows] [--remote origin]
#
# The finished workflow files live in `.github/ci-workflows/`. Agents
# can't install them: their GitHub App tokens have no workflows
# permission (repos/aura-harness/docs/cloud-isolation.md, step I8). This
# script is how a person installs them with their own git, and the merge
# queue, whose token keeps the permission, lands the PR
# (docs/monorepo.md, section 10.10):
#
# 1. It fetches the base branch (`main`) and reads the workflow files from
#    the base's `.github/ci-workflows/`, so the user's checkout, its branch
#    and its local changes don't matter and are never touched.
# 2. It builds on the install branch when the remote has it (a second run
#    adds a commit to the first one's, never force-pushes), else on the
#    base, and copies each file to `.github/workflows/<name>`. Workflows
#    with no file in `.github/ci-workflows/` are left as they are.
# 3. When every file already matches, it changes nothing: if the base has
#    them it says so; if only the branch does it goes to the PR step.
# 4. Otherwise it shows the diff and asks before it commits. The commit is
#    made in a temporary index with git's plumbing, as the user's git
#    identity, and pushed with the user's own credentials as
#    `<commit>:refs/heads/<branch>`, an explicit refspec: it never pushes
#    the base, and it refuses a branch named `main`, `master` or the base.
# 5. It opens the PR with `gh` when the remote is on GitHub and `gh` is
#    logged in (or shows the one already open), else it prints the
#    `gh pr create` command and the compare link.
#
# Pushing a change under `.github/workflows/` over HTTPS needs a token with
# the `workflow` scope (`gh auth refresh -s workflow`); SSH needs nothing
# more than push rights.

set -euo pipefail

say() { printf 'install-ci-workflows: %s\n' "$*"; }
die() {
    say "$*" >&2
    exit 1
}

usage() {
    sed -n '4,5p' "$0" | sed 's/^# \{0,1\}//'
    exit "${1:-0}"
}

base=main
branch=install-ci-workflows
remote=origin
assume_yes=false
open_pr=true

parse_args() {
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --yes | -y) assume_yes=true ;;
            --no-pr) open_pr=false ;;
            --base) base=${2:?--base needs a branch}; shift ;;
            --branch) branch=${2:?--branch needs a name}; shift ;;
            --remote) remote=${2:?--remote needs a name}; shift ;;
            --help | -h) usage 0 ;;
            *) say "unknown argument: $1" >&2; usage 2 ;;
        esac
        shift
    done
}

# The install branch must be a new branch of its own, never the base.
check_branch() {
    git check-ref-format --branch "$branch" >/dev/null 2>&1 ||
        die "not a valid branch name: $branch"
    case "$branch" in
        main | master | "$base")
            die "refusing to push to '$branch': the workflows go in on a branch of their own and a PR" ;;
    esac
}

# Fetch `refs/heads/$1` from the remote and print its commit.
fetch_branch() {
    git fetch --quiet --no-tags "$remote" "refs/heads/$1" || return 1
    git rev-parse --verify --quiet 'FETCH_HEAD^{commit}'
}

remote_has_branch() {
    [[ -n $(git ls-remote --heads "$remote" "refs/heads/$1") ]]
}

# The workflow files in `$base_sha`'s `.github/ci-workflows/`, one per line.
list_templates() {
    git ls-tree --name-only "$base_sha:.github/ci-workflows" 2>/dev/null |
        grep -E '\.ya?ml$' || true
}

# Whether `.github/workflows/` in commit `$1` holds every template as is.
matches() {
    local name want have
    while IFS= read -r name; do
        want=$(git rev-parse "$base_sha:.github/ci-workflows/$name")
        have=$(git rev-parse --verify --quiet "$1:.github/workflows/$name") || return 1
        [[ "$want" == "$have" ]] || return 1
    done <<<"$templates"
}

# Write the tree of `$start` with every template installed; print its id.
# It uses a throwaway index, so the user's index and files stay as they are.
build_tree() {
    local index name blob
    index=$(mktemp)
    rm -f "$index" # read-tree writes a new index; an empty file isn't one
    GIT_INDEX_FILE=$index git read-tree "$start"
    while IFS= read -r name; do
        blob=$(git rev-parse "$base_sha:.github/ci-workflows/$name")
        GIT_INDEX_FILE=$index git update-index --add \
            --cacheinfo "100644,$blob,.github/workflows/$name"
    done <<<"$templates"
    GIT_INDEX_FILE=$index git write-tree
    rm -f "$index"
}

confirm() {
    $assume_yes && return 0
    local answer=''
    read -r -p "Commit and push to $remote/$branch? [y/N] " answer || true
    [[ "$answer" == [yY] || "$answer" == [yY][eE][sS] ]]
}

# Push `$1` as the install branch, with a hint when GitHub wants the
# `workflow` scope.
push_commit() {
    local log status
    log=$(mktemp)
    set +e
    git push "$remote" "$1:refs/heads/$branch" 2>&1 | tee "$log"
    status=${PIPESTATUS[0]}
    set -e
    if [[ $status -ne 0 ]]; then
        if grep -q 'workflow' "$log"; then
            say "GitHub wants the 'workflow' scope to push workflow files:" >&2
            say "run 'gh auth refresh -s workflow' (HTTPS), or push over SSH, then run this again" >&2
        fi
        rm -f "$log"
        die "push failed; nothing changed on $remote"
    fi
    rm -f "$log"
}

TITLE="CI: install the workflows from .github/ci-workflows"
BODY="Installs .github/ci-workflows/ into .github/workflows/ (docs/monorepo.md, section 10.10). Made by scripts/install-ci-workflows.sh."

# `owner/repo` when the remote is on github.com, else nothing.
github_slug() {
    local url
    url=$(git remote get-url "$remote" 2>/dev/null) || return 0
    if [[ "$url" =~ github\.com[:/]+([^/]+/[^/]+)$ ]]; then
        local slug=${BASH_REMATCH[1]}
        echo "${slug%.git}"
    fi
}

print_pr_command() {
    say "open the PR with:"
    printf "  gh pr create --base %s --head %s --title '%s' --body '%s'\n" \
        "$base" "$branch" "$TITLE" "$BODY"
    if [[ -n "$1" ]]; then
        say "or in the browser: https://github.com/$1/compare/$base...$branch?expand=1"
    fi
}

# Show the open PR for the branch, else open one, else print how to.
open_pull_request() {
    local slug url
    slug=$(github_slug)
    if ! $open_pr || [[ -z "$slug" ]] || ! command -v gh >/dev/null 2>&1 ||
        ! gh auth status --hostname github.com >/dev/null 2>&1; then
        print_pr_command "$slug"
        return 0
    fi
    url=$(gh pr view "$branch" --repo "$slug" --json url,state \
        --jq 'select(.state == "OPEN") | .url' 2>/dev/null || true)
    if [[ -n "$url" ]]; then
        say "the PR is open: $url"
        return 0
    fi
    gh pr create --repo "$slug" --base "$base" --head "$branch" \
        --title "$TITLE" --body "$BODY"
}

main() {
    parse_args "$@"
    check_branch
    cd "$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"

    base_sha=$(fetch_branch "$base") || die "no branch '$base' on $remote"
    templates=$(list_templates)
    [[ -n "$templates" ]] || die "$remote/$base has no .github/ci-workflows/*.yml yet"

    if matches "$base_sha"; then
        say "the workflows are already on $remote/$base; nothing to do"
        return 0
    fi
    start=$base_sha
    if remote_has_branch "$branch"; then
        start=$(fetch_branch "$branch") || die "couldn't fetch $remote/$branch"
        say "building on the existing $remote/$branch"
    fi
    if matches "$start"; then
        say "$remote/$branch already has the workflows; nothing to commit"
        open_pull_request
        return 0
    fi

    local tree commit
    tree=$(build_tree)
    git --no-pager diff --stat "$start" "$tree"
    git diff "$start" "$tree"
    if ! confirm; then
        say "stopped; nothing was committed or pushed"
        return 0
    fi
    commit=$(git commit-tree "$tree" -p "$start" -m "$TITLE" -m "$BODY")
    push_commit "$commit"
    say "pushed $commit to $remote/$branch"
    open_pull_request
}

main "$@"
