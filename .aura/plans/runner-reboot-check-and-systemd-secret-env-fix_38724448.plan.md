---
name: Runner reboot check and systemd secret env fix
overview: 'Wait for q878 (roadmap item 4) to land, fix a defect found while reading it: a node started by systemd has no repository token, so the runner can''t push. Land the fix, then reboot the runner machine once while the queue is idle and record what happened under item 4.'
created_at: 2026-12-04T04:50:27Z
author: 80ce61e39e9a3a6db8ec81bd9f8b399903171055ce35b223f5dd97ed9a2315f7
model: claude/claude-opus-5-5
machine: aura-rus317-80ce
todos:
- id: notify
  content: 'Message COO2: the systemd secret env defect, and to hold the hub rebuild until the fix lands'
  status: pending
- id: branch
  content: git_start_task, then merge q878's branch in to build on top of it
  status: pending
- id: fix-unit
  content: 'boot.rs: add EnvironmentFile for secrets.env and the save snippet in install_unit_script'
  status: pending
- id: fix-start
  content: 'snapshots/mod.rs: START_NODE saves the secret env before systemctl start'
  status: pending
- id: warn
  content: 'plans.rs: warn when the claim''s git variable is missing from the node env'
  status: pending
- id: tests
  content: Tests for the unit line, the snippet's filter and the scripts parsing; run cargo test, clippy, fmt and the size check
  status: pending
- id: docs-fix
  content: Roadmap item 4 decision, runner failure-table row, changelog.d entry
  status: pending
- id: wait-q878
  content: Wait until q878 is on origin/main, then git_ship the fix and wait for it to land
  status: pending
- id: reboot
  content: Have COO2/user rebuild the hub, recycle the runner and reboot it once while idle; watch health and the lease
  status: pending
- id: record
  content: Record the reboot result under item 4 and ship it; its landing proves the queue resumed
  status: pending
- id: report
  content: Report to COO2
  status: pending
---

# Runner reboot check and systemd secret env fix

Wait for q878 (roadmap item 4) to land, fix a defect found while reading it: a node started by systemd has no repository token, so the runner can't push. Land the fix, then reboot the runner machine once while the queue is idle and record what happened under item 4.

## Todos

- [ ] Message COO2: the systemd secret env defect, and to hold the hub rebuild until the fix lands
- [ ] git_start_task, then merge q878's branch in to build on top of it
- [ ] boot.rs: add EnvironmentFile for secrets.env and the save snippet in install_unit_script
- [ ] snapshots/mod.rs: START_NODE saves the secret env before systemctl start
- [ ] plans.rs: warn when the claim's git variable is missing from the node env
- [ ] Tests for the unit line, the snippet's filter and the scripts parsing; run cargo test, clippy, fmt and the size check
- [ ] Roadmap item 4 decision, runner failure-table row, changelog.d entry
- [ ] Wait until q878 is on origin/main, then git_ship the fix and wait for it to land
- [ ] Have COO2/user rebuild the hub, recycle the runner and reboot it once while idle; watch health and the lease
- [ ] Record the reboot result under item 4 and ship it; its landing proves the queue resumed
- [ ] Report to COO2

<!-- end of generated header: edit below -->

## Where things stand

q878 (`aura/runner-saves-settings-starts-at-boot-rus314`, PR #465) is not on `origin/main` yet. It is queued behind q877. The runner machine is `aura-queue-8ca31cee`: its `/health` answers 200 (it reports `git_sha: null`, so it can't tell me its build), and it holds the lease `refs/aura-queue/lease` as `runner:aura-queue-8ca31cee`, epoch 11, renewed every few minutes. From this machine I can watch three things without credentials: `/health`, the lease ref on GitHub (owner, epoch, `expires_at` moving forward) and merges on `main`. I can't reboot the runner myself or look at its systemd. This machine has no boxd key, and the runner's node routes and SSH refuse me. The runner also only moves onto a new build when the user's hub runs that build and recycles it. Those two steps go to COO2 and the user.

## The defect found by reading q878

boxd puts each machine's secret placeholders, including the repository's `AURA_GH_<install>_<repo>`, only into the environment of exec sessions. They are not in PID 1's environment, `/etc/environment` or `/etc/aura/machine.env`. I checked this on this machine. Under q878, `aura-node.service` reads only `machine.env`, so a node that systemd starts has no `AURA_GH_*`.

That breaks the runner the next time the hub claims it. `fill_placeholders` in `aura-node/src/cloud_node/plans.rs` looks the claim's git variable up in the node's own environment. It finds nothing and leaves `git.placeholder` as `None`, and `write_git_files` then deletes `~/.config/gh/hosts.yml` and the git credential store. `GhForge::lookup_git_token` then finds no `GH_TOKEN` and no `gh auth token`, so the runner's lease renewals and pushes fail.

The hub claims the runner on every start. Its upgrade path (`claim_runner`, then `install_before_claim`, then `START_NODE`, which now calls `systemctl start`) claims a node that systemd just started. So the step that puts the runner on the q878 build would probably strip its token and stall the queue. A brand-new runner, which q878 resizes before claiming, would never get a token at all. A plain reboot with no hub involved would probably look fine, because the old token files are still on disk. That is why the fix has to land before the runner runs q878, and why the check has to cover a hub claim after the reboot as well as the reboot.

## The fix

The node started by systemd gets the same placeholders as the exec-session node did. Placeholders are only, never tokens, and the node already refuses anything that isn't `bxds_`.

- In `crates/engine/aura-engine-cloud/src/queue_runner/boot.rs`, add `EnvironmentFile=-/etc/aura/secrets.env` to `NODE_UNIT`. The leading `-` means a missing file is harmless.
- In the same file, add a shell snippet that writes the exec session's `AURA_*` variables whose value matches `^bxds_[A-Za-z0-9_.-]+$` to `/etc/aura/secrets.env` with `sudo install -m 0600`. The snippet is safe to run again and again. `install_unit_script` runs it.
- In `crates/engine/aura-engine-cloud/src/snapshots/mod.rs`, run the same snippet in `START_NODE`'s systemd branch before `systemctl start`, so each start by the hub refreshes the file. A test asserts that `START_NODE` contains the snippet, because the snippet has to be copied into the constant.
- In `plans.rs`, log a `warn` when the claim names a git variable that the node's environment doesn't have, naming the variable. This failure is silent today.
- Tests in `boot.rs`, where the fake `sudo` already lets the scripts run:
  - The unit reads the secrets file. This test fails without the fix.
  - The snippet keeps `AURA_GH_X=bxds_abc`, and drops `AURA_X=ghp_real` and `OTHER=bxds_y`.
  - The scripts still parse with `sh -n`.
- Docs: add a Decisions bullet under item 4 in `docs/merge-queue-roadmap.md`, add a row to the failure table in `docs/merge-queue-runner.md`, and write `changelog.d/<branch>.md`.

The fix touches files that q878 adds, so I build it on q878's branch, merged into my task branch, and ship only after q878 is on `origin/main`. The queue runs a pre-q878 build until then, so landing the fix through it is safe. Checks: `cargo test -p aura-engine-cloud queue_runner::boot`, `cargo test -p aura-node cloud_node`, `cargo clippy -p aura-engine-cloud -p aura-node --all-targets -- -D warnings`, `cargo fmt`, and `scripts/check_file_size.sh`.

## The reboot check

1. Tell COO2 about the defect now, with the risk: a hub rebuilt on a `main` that has q878 but not the fix would strip the runner's token when it upgrades it. Ask that the hub rebuild waits for the fix.
2. Once q878 and the fix are both on `main`, ask COO2 or the user to:
   - rebuild the hub so it recycles the runner onto that build;
   - read the queue's state;
   - when nothing is under test, reboot `aura-queue-8ca31cee` once with boxd (or `sudo reboot` on it).

   Open queue PRs (`gh pr list`) help me pick the moment.
3. Watch from here and note the times:
   - `/health` going down and coming back;
   - the lease still owned by `runner:aura-queue-8ca31cee` with `expires_at` moving forward again within a renewal period, and whether the epoch stays the same;
   - after the hub next claims the runner, the lease still renewing, which tests the fix.

   The proof that the queue resumed with no help from the app is my results-doc entry landing on `main` after the reboot. The user can confirm that the app did nothing, from `journalctl -u aura-node` and `/var/log/aura/node.log` on the runner ("Starting the merge queue runner this node ran before it stopped").
4. Write what happened under item 4 in the roadmap (the times, the lease, the resume and the fix) and ship it as a second queue entry. If the reboot shows something else wrong, fix it on that branch with a test first.

## Decisions

- Placeholders go in their own 0600, root-owned `/etc/aura/secrets.env`, not in `machine.env`. `machine.env` is written once from the snapshot, while this file is refreshed on every exec start.
- Only `AURA_*` variables holding a `bxds_` placeholder are saved. Real tokens are never written.
- The node keeps its current claim behaviour (it removes the token files when the variable is missing). Changing that would affect agent machines; the warning makes the case visible instead.
- There are two queue entries: the fix first, because it has to be in the runner's build before the test, then the results.
