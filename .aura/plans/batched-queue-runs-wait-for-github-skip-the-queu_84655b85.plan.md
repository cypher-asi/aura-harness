---
name: 'Batched queue runs: wait for GitHub, skip the queue''s own heads'
overview: Make a batch that passed its checks wait up to about 30 seconds for GitHub to show the heads the queue pushed, and stop the open-PR scan from queuing a branch that is running or whose head the queue made. Each fix gets a test that fails without it. The flaky test behind cause 3 can't be found from here, so failed batches will name their failing tests from now on.
created_at: 2026-12-04T00:57:59Z
author: c0d0ca71cc1052dcfcfcc589d5e21e7b87bf15d0cbf1e50cb13eec62005d20ea
model: claude/claude-opus-5-5
machine: aura-rus305-c0d0
todos:
- id: start
  content: git_start_task for the batched-queue fix
  status: pending
- id: settle
  content: Add integrate/settle.rs read_after_push with SETTLE_WAITS and stub-forge unit tests
  status: pending
- id: use-settle
  content: Use read_after_push in prs_ready (batch.rs) and merge_pr (pull_request.rs, pass &tested)
  status: pending
- id: fake-stale
  content: FakeForge stale_reads; batch and single-PR integration tests that fail without fix 1
  status: pending
- id: made-by-queue
  content: git::made_by_queue and the scan's running / queue-made skips in decide, docs updated
  status: pending
- id: scan-tests
  content: Scan unit tests plus the ended-batch end-to-end scan test
  status: pending
- id: batch-tests-log
  content: Name failing tests in a failed batch's log line and put-back detail
  status: pending
- id: verify
  content: fmt, clippy, cargo test -p aura-exec-merge-queue, file size check, changelog entry
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Batched queue runs: wait for GitHub, skip the queue's own heads

Make a batch that passed its checks wait up to about 30 seconds for GitHub to show the heads the queue pushed, and stop the open-PR scan from queuing a branch that is running or whose head the queue made. Each fix gets a test that fails without it. The flaky test behind cause 3 can't be found from here, so failed batches will name their failing tests from now on.

## Todos

- [ ] git_start_task for the batched-queue fix
- [ ] Add integrate/settle.rs read_after_push with SETTLE_WAITS and stub-forge unit tests
- [ ] Use read_after_push in prs_ready (batch.rs) and merge_pr (pull_request.rs, pass &tested)
- [ ] FakeForge stale_reads; batch and single-PR integration tests that fail without fix 1
- [ ] git::made_by_queue and the scan's running / queue-made skips in decide, docs updated
- [ ] Scan unit tests plus the ended-batch end-to-end scan test
- [ ] Name failing tests in a failed batch's log line and put-back detail
- [ ] fmt, clippy, cargo test -p aura-exec-merge-queue, file size check, changelog entry
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## What happened, and where it lives

All three causes are in `repos/aura-harness/crates/exec/aura-exec-merge-queue`. The git history matches ENG21's reading. At 00:28:36 the queue pushed `65f99fb5a9` and `85c48eb327` to the branches of q831 and q832. Those are the batch's tested links. Neither landed, and q831 was merged again on its own at 00:31:31.

**Cause 1.** In `src/integrate/batch.rs`, `land_chain` pushes each link to its PR's branch. Then `prs_ready` reads every PR once with `forge.pr(number)`. If the head isn't the link yet, it returns false and the batch ends as `BatchOutcome::Single`. GitHub shows a push a few seconds late, so a batch that passed can land nothing. The single-entry path has the same race. In `src/integrate/pull_request.rs`, `merge_pr` returns `Stop::Moved` when the head doesn't match, and the entry is fetched, merged and fully re-checked again.

**Cause 2.** `src/scan.rs` `decide` skips a PR only when some entry has exactly its branch and head. Every entry of a batch is `Running` (`claim_batch`). Between `push_to_branch` and the landing, each PR's head is the queue's own merge commit. A scan in that window doesn't match it to any entry, and `enqueue` adds a new entry behind the running one. That is q858. After a batch ends, the branches keep the queue's links while their entries go back to `Queued`. The scan then rewrites those entries' heads and origins (`Enqueued::Updated`, `found_on_github`).

**Cause 3.** The failing test's name is only in the cloud runner's log. GitHub shows no comments or statuses on PRs #424 and #442 to #444, or on their heads. A failed batch tells no PR and pushes nothing, so nothing on GitHub names the test. I can't find it from here, and I won't guess at a fix.

## Fix 1: wait for GitHub to show the push

Add `src/integrate/settle.rs` with one helper and a schedule:

```rust
pub(super) const SETTLE_WAITS: [Duration; 7] = [250ms, 500ms, 1s, 2s, 4s, 8s, 14s]; // about 30 s
pub(super) async fn read_after_push(forge: &dyn Forge, number: u64, pushed: &str,
    before: &str, waits: &[Duration]) -> Result<PullRequest, ForgeError>
```

The helper reads the PR. While the PR is open and still shows `before` (the head the queue tested, from before its push), it sleeps for the next wait and reads again. It returns at once when the PR shows `pushed`, is closed or merged, or shows any other head. A real push by someone else therefore still ends the batch immediately, as it does today. Only a stale view is waited out.

- `prs_ready` in `batch.rs` uses it, with `link.merged` as pushed and `link.entry.head` (the tested branch tip) as before. Its log line names the head it saw.
- `test_and_merge` in `pull_request.rs` passes `&tested` to `merge_pr` instead of `entry`. The two differ only in `head`. `merge_pr` then uses `read_after_push(forge, number, landing, &entry.head, &SETTLE_WAITS)` instead of `forge.pr(number)`. This keeps `merge_pr` at seven arguments.
- Unit tests in `settle.rs` use a small stub `Forge` and zero waits. They check three cases: a stale view then the push gives two reads, another head gives one read, and a view that stays stale gives one read per wait plus one.

## Fix 2: the scan skips running branches and the queue's own commits

- `git.rs` gets `pub(crate) async fn made_by_queue(dir, sha, timeout) -> bool`. It runs `git log -1 --format=%ce <sha> --` and compares the result to `COMMITTER_EMAIL`. It returns false for a sha that isn't hex, a commit the repo doesn't have, or any git error. The queue makes its merge commits in its own worktree, so the repo that scans (the runner's, or the hub's when it lands) has them.
- `pick` and `decide` take a new `made_by_queue: &dyn Fn(&str) -> bool`. `scan` fills it in by checking each agent-branch PR's head against `queue.repo().top` before calling `pick`. `pick` is used only inside the crate.
- `decide` checks in this order. An exact branch and head match keeps its current reason. Then a branch with a `Running` entry is skipped as "its branch has an entry running". Then a queue-made head is skipped as "its head is a commit the merge queue made". These checks move into a small helper so `decide` stays under 50 lines.
- The module docs' invariants list both new skips. The scan's next pass (every 5 minutes) still catches a hand push made while an entry was running.

## Cause 3: make the next failed batch name its tests

I can't fix a test I can't name, so the report will say so. In `src/processor/batch.rs`, a failed batch's info log line and the put-back detail ("its batch of N failed; testing fewer together") will add the failing test names from `failure.tests` when there are any. The next time a batch fails while each entry passes alone, the entries and the runner log name the flaky test. This touches no QUEUE tab or hub code, which is RUS304's area.

## Tests that fail without the fixes

- `tests/it/support/forge.rs` gets `pub stale_reads: AtomicUsize`. While it is non-zero, each `pr()` read takes one off and returns the PR as last shown, without refreshing its head from origin. The shared tail of `view` becomes a `shown(&FakePr)` helper.
- `tests/it/batch.rs` gets a new test. A forge batch of two runs with `stale_reads = 2`, and `process_step` must return both entries merged after one test run, with main moved once. Without the fix the batch ends and returns nothing.
- `tests/it/pull_requests.rs` gets a new test. One entry with a recording test command and `stale_reads = 1` merges after exactly one check run. Without the fix the check runs twice.
- `src/scan/tests.rs` gets new tests for a branch with a running entry and for a queue-made head. The existing table test stops expecting a moved head to be queued while the branch's entry is `Running`.
- `tests/it/scan.rs` gets an end-to-end test of a batch of two through the forge. A `before_next_merge` hook closes the second PR, so the batch ends with the first branch at the queue's link. A scan then queues nothing and gives the queue-made reason, and the first entry keeps its head and origin. Without the fix it is queued as `Updated`.

## Shipping

- The changelog entry goes in `repos/aura-harness/changelog.d/<branch suffix>.md`.
- From `repos/aura-harness`, run `cargo fmt`, `cargo clippy -p aura-exec-merge-queue --all-targets -- -D warnings`, `cargo test -p aura-exec-merge-queue` and `bash scripts/check_file_size.sh`. `tests/it/batch.rs` stays under 500 lines.
- Ship with `git_ship`. The batch setting in `.aura/merge-queue.toml` doesn't change.
- The fix runs wherever the queue runs. The cloud runner needs its binary rebuilt from main, and the user's desktop app (the hub's queue and scan) needs a rebuild and restart.
