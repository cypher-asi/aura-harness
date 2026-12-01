---
name: Archive merged and superseded branches
overview: Delete ten merged branches on origin of cypher-asi/aura-harness and tag-then-delete the seven superseded RUS205 Postgres branches, each push pinned to its verified tip with --force-with-lease. No code changes, nothing queued.
created_at: 2026-12-01T18:36:29Z
author: 1efcc538a4900a969eee984ea7f4bd53309a1eecb1ff5fb4723888b14ccdbbcc
model: claude/claude-opus-5-5
machine: aura-eng9-1efc
todos:
- id: verify
  content: Re-check each listed branch's tip with git ls-remote just before pushing
  status: pending
- id: delete-merged
  content: Delete the 10 merged branches with --force-with-lease pinned to their SHAs
  status: pending
- id: tag-rus205
  content: Push archive/<branch> tags for the 7 RUS205 branches at their tips and confirm
  status: pending
- id: delete-rus205
  content: Delete the 7 RUS205 branches with --force-with-lease after their tags exist
  status: pending
- id: report
  content: Re-list origin and report the per-branch outcome table to COO2
  status: pending
---

# Archive merged and superseded branches

Delete ten merged branches on origin of cypher-asi/aura-harness and tag-then-delete the seven superseded RUS205 Postgres branches, each push pinned to its verified tip with --force-with-lease. No code changes, nothing queued.

## Todos

- [ ] Re-check each listed branch's tip with git ls-remote just before pushing
- [ ] Delete the 10 merged branches with --force-with-lease pinned to their SHAs
- [ ] Push archive/<branch> tags for the 7 RUS205 branches at their tips and confirm
- [ ] Delete the 7 RUS205 branches with --force-with-lease after their tags exist
- [ ] Re-list origin and report the per-branch outcome table to COO2

<!-- end of generated header: edit below -->

## What the remote looks like now

I ran `git ls-remote --heads --tags origin` and `git fetch origin --prune`, then counted commits ahead of `origin/main` (tip `15d1e9d2`). There are no tags on origin yet.

- The ten branches in the delete list are all **0 ahead of main**. Their tips are: coordinator-token-burn `675bc402`, token-burn-fixes `1095bbd0`, postgres-channels-copy-rus197 `3b68ef5a`, postgres-file-checkpoints-copy-fen6 `5f75be6c`, postgres-integrations-copy-rus204 `60db56c4`, postgres-phase-5-owed-reports-rus199 `597acdb3`, postgres-phase-5-workflows-2-rus201 `73f56746`, postgres-traces-copy-rus209 `094e4e92`, stop-store-prs-conflicting-2-rus204 `10bc9361` and archive-merged-and-superseded-branches-eng8 `c260e167`.
- `aura/make-main-pass-its-checks-rus212` and `aura/stop-store-prs-conflicting-3-rus204` **no longer exist on origin**. They were already deleted, most likely when PRs #320 and #321 merged, so there is nothing to do for them.
- All seven RUS205 branches **match the tips in the brief**: memories `7e20c500`, channels `f842a5ee`, workflows `747f6061`, app-files `e0595c29`, owed `aaa0582c`, integrations `31a3c164` and sessions `b3a01e25`.

## How the archive runs

Every delete is pinned to the tip shown above. If a branch moved after I checked it, the push is rejected and that branch is reported as blocked.

- For each merged branch: `git push origin --force-with-lease=refs/heads/aura/<b>:<full sha> :refs/heads/aura/<b>`.
- For each RUS205 branch: first push the tag with `git push origin <full sha>:refs/tags/archive/aura/<b>`, then confirm it with `git ls-remote --tags origin`. Only after that, delete the branch with the same lease form. If the tag push fails, the branch stays and is reported as blocked.
- The tag name is `archive/<branch>`, which gives `archive/aura/postgres-...-rus205`.

If the tools or GitHub refuse a delete or a tag push, I stop and report the exact error. I will not work around it with the API or any other route. `main` and every unlisted branch, including `aura/clear-model-fallback-choice-rus211`, `aura/split-files-over-500-lines-2-rus202` and this task's own working branch, are left alone. I won't call `git_ship`, commit anything or queue anything.

## Finish

After the pushes I run `git ls-remote --heads --tags origin` once more to check the result. Then I send COO2 a table that gives each branch one of these outcomes: deleted, tagged and deleted, already gone, or blocked with the error.
