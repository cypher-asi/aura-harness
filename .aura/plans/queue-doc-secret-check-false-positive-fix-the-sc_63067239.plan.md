---
name: 'Queue doc secret check: false positive, fix the scanner'
overview: The flagged doc holds no credential. The checkpoint scanner's `sk-` pattern matched the branch name `task-todos-not-updating-when-completed-2`. Anchor the scanner's token patterns on a word boundary so ordinary words like "task-" stop tripping it.
created_at: 2026-12-09T02:37:01Z
author: 14b9217b1a673ae26e772f86d81b09487401d927e352b0577d6b784eab19ab66
model: claude/claude-opus-5-5
machine: aura-eng150-14b9
todos:
- id: scan-fix
  content: Anchor the checkpoint scanner's token patterns on a word boundary and extend the test
  status: pending
- id: changelog
  content: Add a changelog.d fragment
  status: pending
- id: verify
  content: Run fmt, clippy and the checkpoint tests for aura-exec-tools
  status: pending
- id: ship
  content: Ship through the merge queue and report to COO2
  status: pending
---

# Queue doc secret check: false positive, fix the scanner

The flagged doc holds no credential. The checkpoint scanner's `sk-` pattern matched the branch name `task-todos-not-updating-when-completed-2`. Anchor the scanner's token patterns on a word boundary so ordinary words like "task-" stop tripping it.

## Todos

- [ ] Anchor the checkpoint scanner's token patterns on a word boundary and extend the test
- [ ] Add a changelog.d fragment
- [ ] Run fmt, clippy and the checkpoint tests for aura-exec-tools
- [ ] Ship through the merge queue and report to COO2

<!-- end of generated header: edit below -->

## Findings

- `repos/aura-harness/docs/merge-queue-reliability.md` on main holds no credential. The only match for the checkpoint scanner's patterns is the branch name `task-todos-not-updating-when-completed-2` in the timeline table. `ta` + `sk-` + 35 more characters matches `sk-(?:ant-|proj-)?[A-Za-z0-9_\-]{32,}`, which has no left boundary.
- PR #904 (`2e1ada5370` plus its merge commit) never touched the doc. Its added lines hold no credential.
- I scanned every version of the doc in main's history and in all 311 `refs/aura/wip/*` refs. They match only that same branch name.
- No `aura/unstick-merge-queue-build-exits-127-eng143` branch and no wip ref named for ENG143 is left on the remote, so there's nothing to delete.

## Change

- In `crates/exec/aura-exec-tools/src/git_tool/checkpoint/scan.rs`, prefix the patterns that start with a letter with `\b`. GitHub push protection anchors the same formats, so the scanner will match what GitHub matches.
- In `checkpoint/tests/snapshot.rs`, extend the test: a branch name like `task-todos-not-updating-when-completed-2` must not look secret, and an `sk-` key after `=` or a quote still must.
- Leave the doc unchanged. The scanner fix stops the flag for this file and for any other file that names a `task-...` branch.
- Add a changelog fragment in `repos/aura-harness/changelog.d/`.

## Decisions

- Fix the scanner rather than rename the branch in the doc. Rewording the doc would only fix this one file.
