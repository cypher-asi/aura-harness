---
name: Keep task history out of checkout updates
overview: Separate runtime task writes from versioned files and give already-blocked checkouts a lossless repair path. Keep Git’s existing conflict and local-commit protections.
created_at: 2026-12-08T00:03:07Z
author: e7b69801be7d0df3740e20caea7998606c3b67fd5caf8f2d4339acfc189cc036
model: chatgpt/gpt-6.2-astra
machine: aura-rus700-e7b6
todos:
- id: store
  content: Move runtime persistence outside versioned paths and retain legacy reads.
  status: pending
- id: repair
  content: Provide lossless recovery for already-blocked paths without bypassing genuine conflicts.
  status: pending
- id: fixtures
  content: Test tracked and untracked collisions, safe fast-forwards, staged edits and local commits in temporary repositories.
  status: pending
- id: ship
  content: Document, verify, ship and check target ancestry.
  status: pending
---

# Keep task history out of checkout updates

Separate runtime task writes from versioned files and give already-blocked checkouts a lossless repair path. Keep Git’s existing conflict and local-commit protections.

## Todos

- [ ] Move runtime persistence outside versioned paths and retain legacy reads.
- [ ] Provide lossless recovery for already-blocked paths without bypassing genuine conflicts.
- [ ] Test tracked and untracked collisions, safe fast-forwards, staged edits and local commits in temporary repositories.
- [ ] Document, verify, ship and check target ancestry.

<!-- end of generated header: edit below -->

## Why the follower stops
`event_loop/tasks/mod.rs` persists changing records under `.aura/tasks`. Ignore rules neither protect tracked files nor apply to arbitrary user repositories. `local_git/sync.rs` correctly refuses an update when a dirty path also changes upstream. Removing that check would expose local work to loss.

## Persistence and legacy repair
Route new writes and atomic temporary files to per-workspace storage outside the checkout. Update `tasks/board.rs` and `tasks/state.rs` so reload, plan links and checks use the same store. Continue reading legacy records without rewriting their source, with the local store taking precedence by task ID.

For an existing collision, provide an explicit, path-scoped repair that preserves the original task bytes and distinguishes the index from the working copy. Leave staged changes and ambiguous records blocked with actionable instructions. Never reset a checkout, overwrite an archive or change local commits as part of task migration. Protect ignored but untracked legacy files from an incoming tracked addition too.

## Verification and release
Exercise the persistence path and real follower against disposable Git repositories, checking task history, working bytes, index blobs and refs before and after the operation. Document recovery in `docs/local-git.md`, run the focused tests and repository checks, ship and verify the resulting commit is on the remote target. Report deployment identity separately from source ancestry.
