#!/usr/bin/env bash
# How fast the merge queue lands entries, from git alone (read-only).
#
#   bash scripts/queue-speed.sh [since] [ref]
#
# `since` is anything `git log --since` takes (default: 24 hours ago),
# `ref` the target branch (default: origin/main). For every merge the
# queue made on the target's first-parent line ("... (qN) through the
# merge queue") it prints:
#
#   gap     minutes since the queue's previous landing
#   wait    minutes from the branch's last commit (about when it was
#           pushed into the queue) to its landing
#
# and then medians, means and the longest wait. `wait` is an upper bound
# on time in the queue (an agent may push a while after committing); the
# queue's own `merge-history.jsonl` has the exact enqueue and start times
# where it can be read (see docs/merge-queue-runner.md).
set -euo pipefail

since="${1:-24 hours ago}"
ref="${2:-origin/main}"

git log --first-parent "$ref" --since="$since" --reverse \
    --format='%H %ct %P|%s' |
    grep 'through the merge queue' |
    while IFS='|' read -r head subject; do
        read -r _ landed _ branch_tip <<<"$head"
        pushed=$(git show -s --format=%ct "$branch_tip")
        id=$(sed -n 's/.*(\(q[0-9]*\)).*/\1/p' <<<"$subject")
        echo "$id $landed $pushed"
    done |
    awk '
    function median(a, n,   i, j, t) {
        for (i = 2; i <= n; i++) {
            t = a[i]
            for (j = i - 1; j >= 1 && a[j] > t; j--) a[j + 1] = a[j]
            a[j + 1] = t
        }
        if (n == 0) return 0
        return (n % 2) ? a[(n + 1) / 2] : (a[n / 2] + a[n / 2 + 1]) / 2
    }
    BEGIN { printf "%-6s %8s %8s\n", "entry", "gap", "wait" }
    {
        wait = ($2 - $3) / 60
        gap = (NR > 1) ? ($2 - last) / 60 : -1
        last = $2
        n++
        waits[n] = wait; wsum += wait
        if (wait > wmax) { wmax = wait; wid = $1 }
        if (gap >= 0) { g++; gaps[g] = gap; gsum += gap }
        if (gap >= 0) printf "%-6s %7.1fm %7.1fm\n", $1, gap, wait
        else printf "%-6s %8s %7.1fm\n", $1, "-", wait
    }
    END {
        if (n == 0) { print "no queue merges in range"; exit }
        printf "\nlandings: %d\n", n
        if (g > 0) printf "gap:  median %.1fm, mean %.1fm\n", median(gaps, g), gsum / g
        printf "wait: median %.1fm, mean %.1fm, longest %.1fm (%s)\n", median(waits, n), wsum / n, wmax, wid
    }'
