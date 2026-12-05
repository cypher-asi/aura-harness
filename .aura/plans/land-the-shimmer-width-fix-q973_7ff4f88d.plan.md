---
name: Land the shimmer width fix (q973)
overview: 'Bring RUS346''s shimmer width fix (aura/shimmer-width-fix-rus346, PR #494) up to date with main fd259232, resolve the one-line test module conflict keeping both sides, verify, and put it back in the merge queue.'
created_at: 2026-12-04T08:00:42Z
author: 22e79714066abaf62a63ec0567e4ce177393546f62f6d761a9fa6d2cc192bb6b
model: claude/claude-opus-5-5
machine: aura-rus348-22e7
todos:
- id: merge
  content: Merge origin/aura/shimmer-width-fix-rus346 into my branch and resolve paint/tests/mod.rs keeping mod content, icon_column and prose
  status: pending
- id: checks
  content: Run fmt check, clippy -D warnings, aura-desktop and aura-ui-widgets tests, check_file_size.sh
  status: pending
- id: ship
  content: 'git_ship the branch and report queue status to COO2, noting PR #494 is superseded'
  status: pending
---

# Land the shimmer width fix (q973)

Bring RUS346's shimmer width fix (aura/shimmer-width-fix-rus346, PR #494) up to date with main fd259232, resolve the one-line test module conflict keeping both sides, verify, and put it back in the merge queue.

## Todos

- [ ] Merge origin/aura/shimmer-width-fix-rus346 into my branch and resolve paint/tests/mod.rs keeping mod content, icon_column and prose
- [ ] Run fmt check, clippy -D warnings, aura-desktop and aura-ui-widgets tests, check_file_size.sh
- [ ] git_ship the branch and report queue status to COO2, noting PR #494 is superseded

<!-- end of generated header: edit below -->

## Where things stand

RUS346's branch `aura/shimmer-width-fix-rus346` holds the complete fix: a new `paint/brush/content.rs`, changes to `brush/prose.rs`, `text/mod.rs` and `aura-ui-widgets/src/animation/shimmer.rs`, tests in `paint/tests/content.rs`, and a changelog entry. Queue entry q973 failed only on a merge conflict with main.

A trial merge (`git merge-tree origin/main origin/aura/shimmer-width-fix-rus346`) shows exactly one conflicting file, `repos/aura-harness/crates/surface/aura-desktop/src/paint/tests/mod.rs`. Both sides added one test module next to `mod prose;`: main (q971) added `mod icon_column;` and the fix added `mod content;`. `brush/mod.rs` auto-merges cleanly into `buttons`, `content`, `glyphs`, `prose`.

## How it will be landed

I may only push my own branches, so the work happens on my current branch `aura/land-the-shimmer-width-fix-rebase-q973-rus348`, which already sits on main fd259232. I merge `origin/aura/shimmer-width-fix-rus346` into it (a merge rather than a rebase, since that branch already carries merge commits from main), and resolve the conflict by keeping both modules in alphabetical order:

```rust
mod content;
mod icon_column;
mod prose;
```

Nothing else in the fix changes. RUS346's changelog entry `changelog.d/shimmer-width-fix-rus346.md` stays as written, because renaming it is not needed for the merge.

## Checks before shipping

From `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-desktop` (and `cargo test -p aura-ui-widgets`, since the fix touches `shimmer.rs`)
- `bash scripts/check_file_size.sh`

If a check fails because of how main and the fix interact, I make only the smallest change the merge needs and note it in the report.

## Shipping and follow-up

`git_ship` commits, pulls main again, pushes my branch and queues it. That opens a new PR from my branch; PR #494 on RUS346's branch is superseded, which I will say in the report so COO2 can close it. I report once it is queued, and again if the queue rejects it.
