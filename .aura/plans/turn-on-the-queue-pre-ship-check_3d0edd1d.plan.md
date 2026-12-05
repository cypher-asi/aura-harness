---
name: Turn on the queue pre-ship check
overview: Both builds that read `.aura/merge-queue.toml` are on q1001 (main at 16:51 UTC, which includes q978). So the plan is to land the `preship` line through the merge queue, prove with a second ship that the pre-ship step runs, and record the outcome in the reliability doc.
created_at: 2026-12-04T20:33:51Z
author: f37e19a3621486f8757df7ca97916665ec9d7cb9b91e80920643c541f63dfa20
model: claude/claude-opus-5-5
machine: aura-rus400-f37e
todos:
- id: branch
  content: Start a fresh task branch with git_start_task
  status: pending
- id: config
  content: Add the preship line to .aura/merge-queue.toml
  status: pending
- id: doc1
  content: Record the build evidence and the 'on' status in merge-queue-reliability.md, plus a changelog fragment
  status: pending
- id: ship1
  content: git_ship the config change and wait for it to land on main
  status: pending
- id: verify-runner
  content: Confirm the runner still lands entries after it and /health answers
  status: pending
- id: ship2
  content: On a new branch, record the verification in the doc and ship; confirm git_ship ran the pre-ship step
  status: pending
- id: report
  content: Report the evidence, the setting's state and the q1050 rebuild follow-up to COO2
  status: pending
---

# Turn on the queue pre-ship check

Both builds that read `.aura/merge-queue.toml` are on q1001 (main at 16:51 UTC, which includes q978). So the plan is to land the `preship` line through the merge queue, prove with a second ship that the pre-ship step runs, and record the outcome in the reliability doc.

## Todos

- [ ] Start a fresh task branch with git_start_task
- [ ] Add the preship line to .aura/merge-queue.toml
- [ ] Record the build evidence and the 'on' status in merge-queue-reliability.md, plus a changelog fragment
- [ ] git_ship the config change and wait for it to land on main
- [ ] Confirm the runner still lands entries after it and /health answers
- [ ] On a new branch, record the verification in the doc and ship; confirm git_ship ran the pre-ship step
- [ ] Report the evidence, the setting's state and the q1050 rebuild follow-up to COO2

<!-- end of generated header: edit below -->

## What I confirmed before planning

The risk is a build that predates q978 (`bbf34721a8`, landed 2026-12-04 15:20:53 UTC). Such a build parses `.aura/merge-queue.toml` with `deny_unknown_fields` and doesn't know `preship`. Here is what each reader runs and how it gets updated.

**Cloud queue runner (aura-queue-8ca31cee).** The app's runner supervisor updates it (`aura-app` `factory/runner/supervisor.rs`, `Action::Upgrade`). It recycles the runner onto the hub's cloud build whenever the two builds differ and no run is under way. It never updates itself. Its `GET /health` reports `git_sha` `37271e947176` and `build` `7e3d8e3a1e8b80b5`, and it started at 19:01:44Z. `37271e9471` is q1001 (16:51:56 UTC), and `git merge-base --is-ancestor bbf34721a8 37271e947176` succeeds. At that commit `config.rs` lists `preship` as a known field (`preship: Option<String>` with a test that parses it). It does not have q1050's tolerance for unknown keys, but it doesn't need it for this key.

**Hub/app.** The hub gives machines a cloud build that it rebuilds with `scripts/build-cloud-binary.sh` from the source tree it was built from (`aura-engine-cloud` `snapshots/cloud_build.rs`). That script stamps the tree's HEAD as `git_sha`. A rebuild runs only when the cloud build is older than the hub's own executable. This turn's commit-tools note says "hub build 7e3d8e3a1e8b80b5", the same digest as the runner. My own node was installed by the hub at 20:29:31 and its `/health` also reports `37271e947176`. At 15:49 the hub's cloud build was q977 (`ffb803bc8c8b`, per merge-queue-roadmap.md). So the app was rebuilt after that, and the tree it rebuilt from was at q1001. My channel prompt lacks q1037's member text (19:33), so the app is no newer than about q1036. The one thing I can't read from a cloud machine is the desktop app's own `app.git` boot record. Two things make that gap acceptable:
- While the runner is on, the app reads the config only through `target_in`/`resolve_target`. On a parse failure those fall back to `main`, which is this repo's target anyway.
- The strict check parse (`with_checks`) runs only where entries are tested, which is the runner. The app's local processor would only parse it after a hand-back.

**Decision:** both builds include q978. The setting goes on.

## Phase 1: land the line

- Call `git_start_task` for a fresh branch.
- Add `preship = "bash .aura/queue-check.sh test"` to `.aura/merge-queue.toml`, with a short comment above it.
- Update `repos/aura-harness/docs/merge-queue-reliability.md`:
  - Mark fix 1's row and the "preship line waits for the builds" decision as done.
  - Note the evidence: both builds' `git_sha`, the build digest, and how the runner and hub get updated.
  - Add a pointer after the finding at line 31 that says the line is now on.
- Add a changelog fragment in `repos/aura-harness/changelog.d/<branch>.md`, with a `### ` title and a `##### Changed` section.
- Ship with `git_ship`. This ship doesn't run pre-ship yet, because git_ship reads `preship` from the fetched target. The queue runs every check for it, because the queue config changed.

## Phase 2: check that it works

- Poll `git fetch origin main` until the merge lands, then confirm main's `.aura/merge-queue.toml` carries the line.
- Confirm the runner still lands entries after it. Each entry's checks are parsed from the target's config, so a refusal would fail every later entry. Also confirm its `/health` still answers.
- On a second fresh branch, record the verification in the doc's status and ship it.
- That ship should run the pre-ship step. Expect git_ship's answer to say ``bash .aura/queue-check.sh test` passed in Ns``, and `aura-preship.log` to appear in the checkout's git dir. A docs-and-fragment change runs only the `changelog_fragments` check, which keeps it short.

## What could go wrong

- If the runner refuses the config after all, entries fail with a config parse error. The fix would be a revert of the line through the queue. The runner knows the key, so a file without it parses fine.
- The current hub build (q1001) predates q1050. On cloud nodes, a pre-ship that times out after 30 minutes or can't start still blocks the ship instead of warning. That stays true until the user rebuilds the app at q1050 or later; then the supervisor and node updates bring the runner and nodes onto it. I'll record this in the doc and the report as a follow-up for the user, not a blocker. `AURA_PRESHIP=0` is the escape hatch.
- If my own verification ship's pre-ship fails on a real test failure, I'll fix it or report it. The ship won't push until then.
