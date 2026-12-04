---
name: 'Merge queue gap 00:15-00:33: batch of q830-q833'
overview: Read-only investigation, finished. The queue isn't stuck. The 18-minute gap came from the first two batch runs since batch = 4 turned on. The batch of four failed its checks on a tree that later passed when every entry ran alone, and the batch of two passed but landed nothing. All four entries have now landed one at a time. q858 is a harmless leftover.
created_at: 2026-12-04T00:46:22Z
author: a21ef61a76d176166d97d89be9a4120dc727842dc397d8921e765c1d9ace5da8
model: claude/claude-opus-5-5
machine: aura-eng21-a21e
todos:
- id: report
  content: 'Send COO2 the report: cause, cost, q830 result, q858, suggested fixes'
  status: pending
- id: log
  content: If runner log access is granted, read the 00:23-00:28 batch log for the failing test and the prs_ready line
  status: pending
---

# Merge queue gap 00:15-00:33: batch of q830-q833

Read-only investigation, finished. The queue isn't stuck. The 18-minute gap came from the first two batch runs since batch = 4 turned on. The batch of four failed its checks on a tree that later passed when every entry ran alone, and the batch of two passed but landed nothing. All four entries have now landed one at a time. q858 is a harmless leftover.

## Todos

- [ ] Send COO2 the report: cause, cost, q830 result, q858, suggested fixes
- [ ] If runner log access is granted, read the 00:23-00:28 batch log for the failing test and the prs_ready line

<!-- end of generated header: edit below -->

## What I looked at

I changed nothing. I read the lease ref, main's first-parent history, the PR timelines on GitHub (with `gh api`), the cloud build on this machine and the queue code in `crates/exec/aura-exec-merge-queue`. I could not read the runner's queue page or its logs. Its `/health` answers, but `/v1/queue/*` returns 401 without the node token, so I couldn't get the name of the test that failed in the batch. All times below are UTC and come from GitHub; this machine's clock agrees with GitHub's `Date` header.

## Timeline of the gap

- At 00:14:42, PR 438 (q854/q855, RUS301's runner fix) merged.
- From 00:15:06 to 00:22:55, q56 ran: RUS299's `merge-queue-batching-on` (PR 440, merge 1d88939f). It changed `.aura/merge-queue.toml`, so every check ran, which took about 8 minutes. It also set `batch = 4`, which applied from the next run on. Its id is outside the q8xx sequence, which is why the queue view shows nothing between 00:14:58 and 00:33:19. It most likely came from the hub's own numbering, imported at handoff.
- From about 00:23:00 to about 00:28:35, the first batch of four (q830 to q833) ran on 1d88939f. The queue opened PRs 442, 443 and 444 at 00:23:09, 00:23:19 and 00:23:24. The checks failed, so the batch landed nothing, and q830 still carries the note "its batch of 4 failed; testing fewer together".
- From 00:28:36 to about 00:31:30, a batch of two (q831 and q832) ran. It built the chain commits 65f99fb5 and 85c48eb3, passed its checks, and pushed each chain commit to its PR branch. That push only happens after the checks pass (`land_chain` in `integrate/batch.rs`). It still landed nothing (see "Second problem" below).
- After that, each entry ran alone: q831 merged at 00:33:17 (82a7b377), q832 at 00:35:20 (9344a8a2), q833 at 00:39:10 (246a5a10), and q830 at 00:44:08 (7bacb0a3).

The batch of two held q831 and q832 rather than q830 and q831. That means q830 was fourth in the queue's order, which makes q833 the third entry and q830 the fourth of the failed batch.

## Why the batch of four failed

No single entry was at fault. The best explanation is a flaky or load-sensitive test.

- q830 (`aura/live-queue-tab-rus271`, 64 files, mostly `aura-exec-merge-queue`, `aura-ui-terminal`, `aura-app` and `aura-node`) shares no files with q831 to q833, which are `aura-desktop` chat changes.
- The batch tip therefore has the same tree as what finally landed. Merging q830 onto 246a5a10 gives tree `fb6401103a`, the tree of the landed 7bacb0a3.
- Every entry then passed alone, q830 last, on that exact tree.
- The batch differed only in how it ran. It checked the union of the crates every entry touches, with `AURA_QUEUE_BATCH=1` (`--no-fail-fast`), so more test binaries ran at once.
- The queue's diagnosis reruns failing tests once on the batch tip. They failed again there, so the test is load-sensitive rather than randomly flaky, or else it failed for an environmental reason.
- The test's name exists only in the runner's log for the run from about 00:23 to 00:28. The batch path posts nothing to the PRs, by design.

**Is q830 likely to fail by itself?** That question is now settled: it landed alone at 00:44:08.

## Second problem: the batch of two passed but landed nothing

The main branch stayed at 1d88939f until 00:33, and there was only one chain, with no retry. That rules out a moved target. The most likely cause is `prs_ready` in `integrate/batch.rs`. It reads each PR straight after pushing its chain commit, but GitHub's pulls API reports the new head a few seconds late. `now.head != link.merged` then ends the batch as "A PR changed while its batch was tested", and the planner switches to one entry at a time. The runner's log line would confirm it.

These were the first two batch runs since `batch = 4` turned on. A batch has never landed through PRs on this repo yet. The tests in `tests/it/batch.rs` use a fake forge that updates PR heads instantly, so they can't catch this.

**Suggested fix (code, not made):** in `prs_ready`, treat a head that is still the old tip as lag rather than a change. Poll it for up to about 30 seconds with backoff, and end the batch only for a closed PR or a head that is neither the old tip nor the link.

## What the split cost

| Path | Time |
|---|---|
| Batch of four, failed | about 5.5 min |
| Batch of two, passed but not landed | about 2.9 min |
| Four single runs (1.8 + 1.8 + 3.7 + 4.8) | about 12.1 min |
| **Actual: 00:23:00 to 00:44:08** | **about 21 min** |
| One at a time from 00:23 | about 12.5 min, done by about 00:35:30 |
| Batch of four, had it passed and landed | about 6 min |

Batching made this stretch about 8.5 minutes slower than plain single runs. Without the flaky test and the PR-head race it would have saved about 6 minutes.

## Lease, runner and build

- **The hub doesn't hold the lease, and isn't supposed to.** The cloud runner does (`runner:aura-queue-8ca31cee`, epoch 9). It renewed the lease at 00:37:25, 00:39:13 and 00:41:21, and again at about 00:44 with q830's landing.
- **The runner is landing normally.** Its health route answers.
- **The build includes 5c896bb4.** The cloud build the hub hands out (digest 3e0fb7ce3e2c4b77, the same as the hub's build) contains log strings that exist only in commits that reached main through 5c896bb4 (a03e9d04, cbbbd2ef). It also contains RUS299's lease fix (4594797a). The hub builds this binary from the user's checkout. I can't inspect the desktop process itself.

## q858

The PR scan (`scan.rs`, `decide`) queued q858 because PR 443 was still open with a head the queue had pushed itself. That head was 85c48eb3 from the batch's branch push, or 9344a8a2, pushed just before GitHub merged the PR at 00:35:20. Neither matched q832's queued head, so the scan treated it as a re-push. `decide` skips neither a branch whose entry is running nor the queue's own merge commits.

It is harmless. The branch was deleted at 00:35:21 and both commits are on main. When q858 runs alone, `landed_and_gone` records it merged, with "nothing to merge" and no checks or agent notice. If it is claimed inside a batch, `fetch_batch` can't fetch the deleted branch, so that batch falls back to single runs. That costs one fetch, before any test runs.

**Suggested fix (code, not made):** in `decide`, skip a PR whose branch has an entry running, or whose head is a commit the queue made.

## Decisions

- I didn't reproduce the batch's checks locally. The same tree already passed in pieces, and the useful fact, the failing test's name, is in the runner's log. Reading that log needs the node token or the HOST tab.
