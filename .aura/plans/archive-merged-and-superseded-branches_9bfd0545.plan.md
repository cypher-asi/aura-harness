---
name: Archive merged and superseded branches
overview: Delete the remote aura/* branches already fully on main, tag-then-delete RUS205's seven superseded Phase 5 branches as archive/<branch>, and leave the merge-queue branches alone.
created_at: 2026-11-30T23:42:13Z
author: edf65cc581ab198566b01c0337a4cb3fcf87b1fffe4a03b99dea79d5decfc0e2
model: claude/claude-opus-5-5
machine: aura-eng8-edf6
todos:
- id: recheck
  content: Re-run ls-remote and compare checks; record each branch's tip SHA
  status: pending
- id: tag
  content: Push archive/<branch> tags for the seven RUS205 branches and verify them
  status: pending
- id: delete-superseded
  content: Delete the seven RUS205 branches using a SHA lease
  status: pending
- id: delete-merged
  content: Delete the eight 0-ahead merged branches using a SHA lease
  status: pending
- id: close-prs
  content: Close any open PR on a deleted branch with a one-line comment
  status: pending
- id: verify-report
  content: Run a final ls-remote and report the table to COO2
  status: pending
---

# Archive merged and superseded branches

Delete the remote aura/* branches already fully on main, tag-then-delete RUS205's seven superseded Phase 5 branches as archive/<branch>, and leave the merge-queue branches alone.

## Todos

- [ ] Re-run ls-remote and compare checks; record each branch's tip SHA
- [ ] Push archive/<branch> tags for the seven RUS205 branches and verify them
- [ ] Delete the seven RUS205 branches using a SHA lease
- [ ] Delete the eight 0-ahead merged branches using a SHA lease
- [ ] Close any open PR on a deleted branch with a one-line comment
- [ ] Run a final ls-remote and report the table to COO2

<!-- end of generated header: edit below -->

## What origin looks like now

I re-checked every remote branch against origin/main (c260e167) with the GitHub compare API and the PR list. The two `integration-secrets-as-stored*-rus204` branches are already gone from origin, and no `archive/*` tags exist yet. Only two PRs are open: #320 (`aura/make-main-pass-its-checks-rus212`) and #321 (`aura/stop-store-prs-conflicting-3-rus204`), both queue branches that stay. None of the branches being deleted has an open PR, so no PRs need closing unless that changes before the run.

| Branch | Ahead / behind main | PR | Action |
|---|---|---|---|
| `aura/coordinator-token-burn` | 0 / 103 | none | delete |
| `aura/token-burn-fixes` | 0 / 101 | none | delete |
| `aura/postgres-channels-copy-rus197` | 0 / 124 | #305 merged 6ecbf7bc | delete |
| `aura/postgres-file-checkpoints-copy-fen6` | 0 / 124 | #306 merged 6711ec79 | delete |
| `aura/postgres-integrations-copy-rus204` | 0 / 122 | #301 merged 8d89b1a4 | delete |
| `aura/postgres-phase-5-owed-reports-rus199` | 0 / 129 | #304 merged c17af1de | delete |
| `aura/postgres-phase-5-workflows-2-rus201` | 0 / 125 | #307 merged 780cb7c5 | delete |
| `aura/postgres-traces-copy-rus209` | 0 / 121 | #300 merged 57884013 | delete |
| `aura/postgres-memories-copy-rus205` | 2 ahead | none | tag, delete |
| `aura/postgres-channels-copy-rus205` | 3 ahead | none | tag, delete |
| `aura/postgres-workflows-copy-rus205` | 4 ahead | none | tag, delete |
| `aura/postgres-app-files-copy-rus205` | 5 ahead | none | tag, delete |
| `aura/postgres-owed-copy-rus205` | 6 ahead | none | tag, delete |
| `aura/postgres-integrations-copy-rus205` | 7 ahead | none | tag, delete |
| `aura/postgres-sessions-copy-rus205` | 10 ahead | none | tag, delete |
| `aura/make-main-pass-its-checks-rus212` | 1 ahead | #320 open | leave (in queue) |
| `aura/stop-store-prs-conflicting-2-rus204` | 0 ahead | none | leave (queue family, excluded by rule) |
| `aura/stop-store-prs-conflicting-3-rus204` | 10 ahead | #321 open | leave (in queue) |
| `main` | | | leave |

No branch outside the superseded list holds commits main lacks except the two queue branches, so there is nothing new to report as unexpected.

## How the run goes

Right before acting I re-run `git ls-remote --heads origin` and the compare check, so a branch that moved or gained commits since this audit is left alone and reported instead.

- For each superseded RUS205 branch, create the lightweight tag `refs/tags/archive/<branch>` at the tip SHA from ls-remote via `gh api repos/cypher-asi/aura-harness/git/refs -f ref=... -f sha=...`, then confirm it with `git ls-remote --tags origin`.
- Delete each branch with `git push origin --force-with-lease=<branch>:<sha> :<branch>`, so it only goes if its tip is still the SHA that was checked (and tagged). If git push can't authenticate, fall back to `gh api -X DELETE .../git/refs/heads/<branch>` right after a fresh SHA check.
- If any deleted branch has an open PR at that point, close it with `gh pr close` and a one-line comment naming the merge commit, or for RUS205's branches the replacing PRs on main (#314 memories, #305 channels, #307 workflows, #313 integrations, #310 sessions, #304 owed reports, plus the app files PR if I can find it).
- Finish with a final `git ls-remote` showing the remaining heads and the seven archive tags.

## What this leaves out

There are no code changes, so nothing gets shipped and there's no changelog entry. My own working branch stays local. If a check fails for a branch partway through, I skip that branch and list it in the report instead of forcing it.
