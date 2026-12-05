---
name: Queue checks aura-db changelog fragments
overview: 'Make `.aura/queue-check.sh` treat aura-db''s `changelog.d/` and `CHANGELOG.md` as fragment files: changing them runs the harness''s changelog fragment check, not aura-db''s whole check. Tests go next to RUS363''s in `queue_check/fragments.rs`.'
created_at: 2026-12-04T16:45:37Z
author: 778ed294397003efda4c153f2ff10500da1d7621bb7bc34c826bfcfb8a605190
model: claude/claude-opus-5-5
machine: aura-rus364-778e
todos:
- id: wait-rus363
  content: Wait for c6da009c07 to land on origin/main, then merge main into this branch
  status: pending
- id: script
  content: 'Add DB_FRAGMENT_FILES to queue-check.sh: aura-db fragments set fragments+harness, not db; update comments'
  status: pending
- id: tests
  content: Add aura-db fragment tests to queue_check/fragments.rs; expose DB_TEST and harness_using_db
  status: pending
- id: docs
  content: Mention aura-db in changelog_fragments.rs doc; add changelog.d fragment
  status: pending
- id: verify
  content: Run queue_check and changelog_fragments tests, fmt, clippy, file-size check
  status: pending
- id: ship
  content: git_ship and see it through the merge queue
  status: pending
---

# Queue checks aura-db changelog fragments

Make `.aura/queue-check.sh` treat aura-db's `changelog.d/` and `CHANGELOG.md` as fragment files: changing them runs the harness's changelog fragment check, not aura-db's whole check. Tests go next to RUS363's in `queue_check/fragments.rs`.

## Todos

- [ ] Wait for c6da009c07 to land on origin/main, then merge main into this branch
- [ ] Add DB_FRAGMENT_FILES to queue-check.sh: aura-db fragments set fragments+harness, not db; update comments
- [ ] Add aura-db fragment tests to queue_check/fragments.rs; expose DB_TEST and harness_using_db
- [ ] Mention aura-db in changelog_fragments.rs doc; add changelog.d fragment
- [ ] Run queue_check and changelog_fragments tests, fmt, clippy, file-size check
- [ ] git_ship and see it through the merge queue

<!-- end of generated header: edit below -->

## How it works today

RUS363's branch (`aura/fix-broken-changelog-fragment-on-main-rus363`, commit `c6da009c07`, still in the queue, not yet on main) adds a fragment check to `.aura/queue-check.sh`. When an entry changes a harness fragment or `CHANGELOG.md`, it sets `fragments=true`. If the selected crates don't already test the root package `aura`, the script then runs `cargo test -p aura --test it changelog_fragments::`, or `cargo build -p aura --test it` for the build check. That test (`repos/aura-harness/tests/it/changelog_fragments.rs`) already reads every project in `PROJECTS`, aura-db included.

For aura-db, though, any file under `repos/aura-db/` sets `db=true`:

- If the harness doesn't use aura-db, only aura-db's own `cargo test --workspace` runs. aura-db has no fragment test, so its changelog goes unchecked. This is the gap COO2 described.
- The real harness does use aura-db (its `Cargo.lock` lists it). Then a fragment-only change also tests every harness crate that depends on aura-db (`aura`, `aura-app`, `aura-cli`, `aura-desktop`, `aura-store-shadow`). It also runs aura-db's whole suite with a throwaway Postgres. So the fragment does get checked, but only by accident and at full cost. The check would also disappear if `aura` ever stopped depending on aura-db.

## The change

aura-db's changelog files belong to no aura-db crate. They are read only by the fragment check, so the script should treat them that way.

- Add `DB_FRAGMENT_FILES="^${DB_DIR}/(changelog\.d/|CHANGELOG\.md$)"` next to `FRAGMENT_FILES`.
- In the changed-files block, set `db=true` only when a file under `repos/aura-db/` is not a fragment file. Build the list with `grep "^${DB_DIR}/" | grep -vE "$DB_FRAGMENT_FILES" || true` and test it with `-n`, so empty input can't count as a match.
- When `DB_FRAGMENT_FILES` matches, set `fragments=true`. After the selection branches, add `if $fragments; then harness=true; fi`, written as an explicit `if` so it is safe under `set -e`. An aura-db-only fragment change then reaches the existing `needs_fragment_check` and `check_fragments` path with an empty selection, and runs exactly the fragment check.
- Mixed entries work through the existing logic. With aura-db code plus a fragment and a harness that uses aura-db, the db-dependent selection already includes `aura`, so no separate fragment run is added. With a harness that doesn't use aura-db, the fragment check runs before aura-db's own check.
- `needs_postgres` stays false for a fragment-only change, because `db` is false and the selection is empty.
- Update the header comment: the fragment paragraph names aura-db's `changelog.d/` and `CHANGELOG.md`, and the aura-db paragraph says its changelog runs only the fragment check.
- Update the module doc in `tests/it/changelog_fragments.rs` so it lists aura-db among the projects it checks.

## Tests

The tests go in `repos/aura-harness/tests/it/queue_check/fragments.rs`, next to RUS363's. Make `DB_TEST` and `harness_using_db` in `projects.rs` `pub(super)` so `fragments.rs` can use them.

- `an_aura_db_fragment_runs_only_the_fragment_check`: table cases `aura-db/changelog.d/x.md`, `aura-db/CHANGELOG.md`, and an aura-db fragment plus `docs/x.md`. Each runs in a repo that has `aura-db/Cargo.toml` and in `harness_using_db()`. Each expects exactly `[FRAGMENT_TEST]`, with no `DB_TEST` and no harness crates.
- `an_aura_db_fragment_with_aura_db_code_runs_both`: in a repo with aura-db that the harness doesn't use, a fragment plus `aura-db/crates/aura-db/src/lib.rs` gives `[FRAGMENT_TEST, DB_TEST]`. With `harness_using_db()`, it gives `["test -p aura -p store", DB_TEST]` and no extra fragment run.
- Extend the build case: an aura-db fragment's build check gives `[FRAGMENT_BUILD]`.

The existing `an_aura_db_change_runs_its_own_check_and_waits_for_it` uses `aura-db/README.md`, which is not a fragment file, so it keeps its meaning. All files stay well under 500 lines (`fragments.rs` goes from about 48 to about 110).

## Sequencing and shipping

The change edits the same script as RUS363's, so building waits until `c6da009c07` is on `origin/main`. Poll with `git fetch` and `git merge-base --is-ancestor`. Then merge `origin/main` into this task's branch (`aura/queue-checks-aura-db-changelog-fragments-rus364`, which has no commits yet, so this is a fast-forward) and make the edits.

Add a fragment `repos/aura-harness/changelog.d/queue-checks-aura-db-changelog-fragments-rus364.md` with a `### ` title and a `##### Fixed` note.

Verify from `repos/aura-harness` with these commands:

- `cargo test -p aura --test it queue_check::`
- `cargo test -p aura --test it changelog_fragments::`
- `cargo fmt --all -- --check`
- `cargo clippy -p aura --all-targets -- -D warnings`
- `bash scripts/check_file_size.sh`

Then `git_ship`, and fix anything the queue reports on the same branch.
