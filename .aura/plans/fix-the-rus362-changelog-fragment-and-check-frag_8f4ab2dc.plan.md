---
name: Fix the rus362 changelog fragment and check fragments in the queue
overview: Give `finish-runner-boot-proof-2-rus362.md` a `### ` title and `##### Changed` heading so the changelog fragment check passes on main again, and make `.aura/queue-check.sh` run that check whenever an entry changes a harness changelog fragment, so a docs-only entry can't land a broken one again.
created_at: 2026-12-04T16:38:15Z
author: 6bade972fa9fcf93582ef9092c00669f5e6dc1e2347d8410d153849da7d4173c
model: claude/claude-opus-5-5
machine: aura-rus363-6bad
todos:
- id: start
  content: Start the task branch with git_start_task
  status: pending
- id: fragment
  content: 'Give the rus362 fragment a ### title and ##### Changed heading'
  status: pending
- id: verify-fragment
  content: Run aura changelog --check and the changelog_fragments tests
  status: pending
- id: script
  content: Make .aura/queue-check.sh run the fragment check when a harness fragment or CHANGELOG.md changes
  status: pending
- id: tests
  content: Update the queue_check tests and add a_changelog_fragment_runs_the_fragment_check
  status: pending
- id: changelog
  content: Add this branch's own changelog fragment
  status: pending
- id: checks
  content: Run the queue_check tests, fmt and clippy
  status: pending
- id: ship
  content: Ship through the merge queue with git_ship
  status: pending
---

# Fix the rus362 changelog fragment and check fragments in the queue

Give `finish-runner-boot-proof-2-rus362.md` a `### ` title and `##### Changed` heading so the changelog fragment check passes on main again, and make `.aura/queue-check.sh` run that check whenever an entry changes a harness changelog fragment, so a docs-only entry can't land a broken one again.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Give the rus362 fragment a ### title and ##### Changed heading
- [ ] Run aura changelog --check and the changelog_fragments tests
- [ ] Make .aura/queue-check.sh run the fragment check when a harness fragment or CHANGELOG.md changes
- [ ] Update the queue_check tests and add a_changelog_fragment_runs_the_fragment_check
- [ ] Add this branch's own changelog fragment
- [ ] Run the queue_check tests, fmt and clippy
- [ ] Ship through the merge queue with git_ship

<!-- end of generated header: edit below -->

## What broke and why the queue let it through

q996 (merge `e04cdf62`) added `repos/aura-harness/changelog.d/finish-runner-boot-proof-2-rus362.md`. The file holds only a bullet list, with no `### ` title and no `##### ` kind heading, so `changelog_fragments::no_changelog_entry_is_both_in_a_fragment_and_in_the_changelog` (in `repos/aura-harness/tests/it/changelog_fragments.rs`) fails for every entry tested after it.

q996 changed only `docs/merge-queue-roadmap.md`, `docs/merge-queue-runner.md` and the fragment. In `.aura/queue-check.sh`, `NO_CRATE` lists `docs/` and `changelog.d/`, so `harness_selection` returned nothing and the script printed "only docs, changelog fragments or plans changed; nothing to test". The fragment test, which lives in the root `aura` package, never ran. The existing test `docs_changelogs_and_plans_test_nothing_in_the_harness` in `repos/aura-harness/tests/it/queue_check/mod.rs` asserts that behavior.

## Fixing the fragment

Rewrite the fragment in the format `changelog.d/README.md` describes, keeping the bullet's text:

```markdown
### Docs: the third runner reboot check is recorded

##### Changed

- Docs: recorded the third runner reboot check (RUS362) under item 4 of
  ...the existing text, unchanged...
```

Then run `aura changelog --check` (through `cargo run` from `repos/aura-harness`) and `cargo test -p aura --test it changelog_fragments::` to confirm both pass. No new fragment is needed for that change, but the queue-check change below gets its own fragment, `changelog.d/fix-broken-changelog-fragment-on-main-rus363.md`, under `##### Fixed`.

## Running the fragment check when a fragment changes

In `.aura/queue-check.sh`:

- Set a `fragments` flag when the changed files include a harness fragment or changelog, matching `^repos/aura-harness/(changelog\.d/|CHANGELOG\.md$)`. When it is set, also set `harness=true`.
- Add a function `needs_fragment_check` that is true when `fragments` is set and the harness selection doesn't already test the root package: the selection is neither `--workspace` nor contains `aura` as a `-p` value. The root package's name is a new constant `ROOT_CRATE=aura`, since the test lives in its `tests/it/`.
- In the harness step, after the selected crates' check, run that check alone: the build check runs `cargo_build cargo build -p aura --test it`, so the test step finds it built as the rest of the script does, and the test check runs `cargo test -p aura --test it changelog_fragments::`. Plain `cargo test` is used for this one filter, with or without nextest, so its command line is the same everywhere. The "nothing to check" line prints only when neither runs.
- Update the header comment: an entry that only changes docs or plans checks nothing in the harness, and one that changes a harness fragment or `CHANGELOG.md` runs the fragment check.

Only harness fragments trigger it. The gateway's and aura-db's fragments are checked by the same test, but almost every gateway entry carries a fragment, and building the whole harness's root package for each would be costly. The gateway's own checks carry the rule for its changelog (as the test's doc comment says). I'll mention aura-db in the report rather than widen this.

## Tests

In `repos/aura-harness/tests/it/queue_check/mod.rs`:

- Drop `changelog.d/x.md` from `docs_changelogs_and_plans_test_nothing_in_the_harness`, and rename it to `docs_and_plans_test_nothing_in_the_harness`.
- Add `a_changelog_fragment_runs_the_fragment_check`, using the existing `harness()` fixture. A fragment alone (and `CHANGELOG.md` alone) gives `test -p aura --test it changelog_fragments::` for `test` and `build -p aura --test it` for `build`. The same is true with `QUEUE_CHECK_STUB_NEXTEST` set. A fragment with `crates/app/src/lib.rs` gives only `test -p app -p aura`, because the selection already covers the root. A fragment with `Cargo.lock` gives only `test --workspace`. A gateway fragment alone gives only the gateway's test.

Run `cargo test -p aura --test it queue_check::` and `cargo test -p aura --test it changelog_fragments::`, then `cargo fmt --all -- --check` and `cargo clippy -p aura --all-targets -- -D warnings`, from `repos/aura-harness`. The docs (`docs/development.md` already says the queue's tests run the fragment test) need no change. Ship with `git_ship`.

## Decisions

- **Which projects trigger it:** only harness fragments and `CHANGELOG.md`, not the gateway's or aura-db's.
- **How the check runs:** a single filtered `cargo test` of the root package's `it` binary rather than adding `-p aura` to the selection, which would run every root test.
