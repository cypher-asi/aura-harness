---
name: 'Land the info and side panel rollout (PR #447)'
overview: 'Merge main (db24e824) into aura/ds-rollout-info-and-side-panel-rus289, resolve the three conflicts so the drawer heading API from #446 and the shared fold chevron from #447 live in one ListHeading, restore plan files an earlier merge dropped, verify, and requeue.'
created_at: 2026-12-04T01:04:16Z
author: 747ed9023cd7bfcecacc862f284eb16f825dde6029642b0f61c3521adcdf3547
machine: local
todos:
- id: checkout
  content: Check out aura/ds-rollout-info-and-side-panel-rus289 and merge origin/main
  status: completed
- id: heading
  content: 'Resolve list_heading.rs: main''s detail/actions helpers plus the branch''s pub fold_chevron'
  status: completed
- id: tests
  content: Resolve list_heading/tests.rs keeping both sets of tests
  status: completed
- id: doc
  content: Resolve docs/design-system.md Decisions bullets from both rollouts
  status: completed
- id: plans
  content: Restore .aura/plans files the earlier merge dropped from main
  status: completed
- id: verify
  content: Run fmt, clippy and tests for aura-ui-widgets, aura-ui-terminal, aura-desktop and the file-size check
  status: completed
- id: ship
  content: 'Commit the merge, ship on the same branch to requeue PR #447, and report to COO1'
  status: completed
---

# Land the info and side panel rollout (PR #447)

Merge main (db24e824) into aura/ds-rollout-info-and-side-panel-rus289, resolve the three conflicts so the drawer heading API from #446 and the shared fold chevron from #447 live in one ListHeading, restore plan files an earlier merge dropped, verify, and requeue.

## Todos

- [x] Check out aura/ds-rollout-info-and-side-panel-rus289 and merge origin/main
- [x] Resolve list_heading.rs: main's detail/actions helpers plus the branch's pub fold_chevron
- [x] Resolve list_heading/tests.rs keeping both sets of tests
- [x] Resolve docs/design-system.md Decisions bullets from both rollouts
- [x] Restore .aura/plans files the earlier merge dropped from main
- [x] Run fmt, clippy and tests for aura-ui-widgets, aura-ui-terminal, aura-desktop and the file-size check
- [x] Commit the merge, ship on the same branch to requeue PR #447, and report to COO1

<!-- end of generated header: edit below -->

## Where the branch stands

PR #447 (branch `aura/ds-rollout-info-and-side-panel-rus289`, tip `3fdb14b7d`) forked from main at `87ee7a699`. Main has since landed RUS288's chat column and chrome rollout (#446, now `db24e8249`). A trial `git merge-tree` shows exactly three conflicts, all under `repos/aura-harness`: `crates/ui/aura-ui-widgets/src/components/list_heading.rs`, its `list_heading/tests.rs`, and `docs/design-system.md`. `components/mod.rs` auto-merges to `pub use list_heading::{fold_chevron, HeadingEdit, HeadingGap, ListHeading};`, which is what we want.

The two sides do not really overlap in behavior. Main added drawer support to `ListHeading`: the `detail` and `actions` fields, `with_detail`, `with_actions`, `action_columns`, and the private helpers `Label`, `DETAIL_GAP`, `label_spans` and `cut`. The branch renamed the private `chevron` to a public `fold_chevron` (in `design::icon_color`) so item rows that fold draw the same chevron, and documented it. The conflict is only that main's new helpers sit right above the chevron function whose header the branch rewrote.

One more problem turned up: the branch's earlier merge of main (`3fdb14b7d`) dropped 27 files under `.aura/plans/` that main had added. They are not part of this rollout, and landing as-is would delete them from main, so they get restored from main.

## How each conflict is resolved

- **`list_heading.rs`**: keep main's `Label`, `DETAIL_GAP`, `label_spans` and `cut` in full, then the branch's `pub fn fold_chevron` with its doc comment and `#[must_use]`; drop main's private `chevron` header. The `title` method already calls `fold_chevron` after the auto-merge, and the module doc keeps both main's drawer paragraph and the branch's `fold_chevron` sentence. One `ListHeading` type serves both the drawers (detail, actions) and the side panel (shared chevron), with no second chevron function. The file ends near 440 lines, under the 500 limit.
- **`list_heading/tests.rs`**: keep both sets of tests: main's `drawer_heading` and its four drawer tests, and the branch's `an_item_rows_fold_chevron_is_the_headings_in_the_icon_gray`. The imports stay main's (`ButtonContent, CopyVariant, ROW_INSET`); the branch's test reaches its names through `use super::*`.
- **`docs/design-system.md`** (the Decisions list): take the branch's version of the "No blank row follows a section's content" bullet, since the branch made QUEUE and HISTORY's day headings one row and main's text still says they keep their gap until that work lands. Keep all of main's chat column and chrome bullets (code copy buttons, native chat copy, `IconView::chevron`, drawer headers, buttons, header sizes, view headers). Change main's "Those two builders are the only additions to `ListHeading`" to say they are the drawers' only additions, since `fold_chevron` is now exported too. Keep the branch's side panel bullets (`fold_chevron` rows, documents' `Info::list_headings`, `Info::buttons`, KERNEL, REPO's strip, TASKS marks, the footer switch) but drop its last bullet saying code-block copy buttons "keep their look until the rollout": main's `CODE_COPY` bullet replaces it. The Rollout inventory section merged cleanly and already marks both rollouts done.

## Steps

The brief asks for the same branch so PR #447 updates, so no fresh branch from `git_start_task`. Check out `aura/ds-rollout-info-and-side-panel-rus289` at `origin/aura/ds-rollout-info-and-side-panel-rus289` in this worktree; if git refuses because the old author's worktree still holds it, use `git checkout --ignore-other-worktrees`. Then `git merge origin/main`, resolve as above, and `git checkout origin/main -- .aura/plans` to put the dropped plans back.

Checks, run from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings` (the three crates the branch touches; main's #446 touched the same ones, so this catches semantic conflicts outside the three files)
- `cargo test -p aura-ui-widgets` and `cargo test -p aura-ui-terminal`, plus `cargo test -p aura-desktop --lib` if desktop tests are runnable here
- `bash scripts/check_file_size.sh`

If a semantic conflict shows up (for example main's chat code relying on something the branch changed), fix it on the branch so both rollouts' behavior holds, keeping the change minimal.

Finally add a line to `repos/aura-harness/changelog.d/ds-rollout-info-and-side-panel-rus289.md` only if the merge changed user-visible behavior (it should not), and ship with `git_ship` on the same branch so PR #447 updates and requeues. Report to COO1 when it lands or with what blocks it.

## What could go wrong

- The old author's worktree may still have the branch checked out; `--ignore-other-worktrees` is safe because nothing will write there.
- `git_ship` pulls main again; if another entry lands first, resolve again on the same branch.
- Workspace-wide tests are slow; if `aura-desktop` tests need a display, rely on its clippy build and say so in the report.
