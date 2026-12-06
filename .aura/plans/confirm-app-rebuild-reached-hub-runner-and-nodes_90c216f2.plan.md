---
name: Confirm app rebuild reached hub, runner and nodes
overview: Read-only check of which build the local hub, the three cloud merge-queue runners and the cloud nodes run after the user's restart, and what each one still needs to reach q1069 or later.
created_at: 2026-12-05T00:34:12Z
author: 8d7c6bb37da1bbc521c80d0952e3064a1fbeadc6b86a412b3f2fc0e733d8a3a0
machine: local
todos:
- id: recheck-build
  content: Re-check the hub's cloud build finished and is stamped b545e3d310b7
  status: completed
- id: recheck-runners
  content: Re-curl /health on the three runners and grep aura.log for recycle/upgrade
  status: completed
- id: recheck-nodes
  content: Check RUS405's boot outcome and its node health
  status: completed
- id: report
  content: Send COO2 the per-component report with evidence and the outdated-at-claim gap
  status: completed
---

# Confirm app rebuild reached hub, runner and nodes

Read-only check of which build the local hub, the three cloud merge-queue runners and the cloud nodes run after the user's restart, and what each one still needs to reach q1069 or later.

## Todos

- [x] Re-check the hub's cloud build finished and is stamped b545e3d310b7
- [x] Re-curl /health on the three runners and grep aura.log for recycle/upgrade
- [x] Check RUS405's boot outcome and its node health
- [x] Send COO2 the per-component report with evidence and the outdated-at-claim gap

<!-- end of generated header: edit below -->

## What the investigation found so far

This is a read-only check: nothing is changed or restarted. Times are UTC; the machine's local clock is UTC-5.

**Local hub: on main.** The desktop supervisor (pid 683123) started at 00:28:10 and its app child (pid 694295) at 00:29:13. `~/.aura/logs/boots.jsonl` records the new app as git `b545e3d310b7`, built_at and launched_at 2026-12-05T00:29:14Z, pid 694295. The app before it was pid 3753426 on `37271e947176` (q1001). `target/debug/aura` contains the string `b545e3d310b7`. b545e3d3 is current main and includes q1069 (4239cf7da), q1070 and q1071. One caveat: the user's shared checkout has uncommitted changes to `aura-app` (`event_loop/hud.rs` and `coordinator_view/tests.rs`), so both this binary and the cloud build are main plus those local edits.

**Hub's cloud build: rebuilding now.** The hub started `scripts/build-cloud-binary.sh` at 00:29:15 (`aura_engine_cloud::snapshots::cloud_build: rebuilding the cloud build`). At 00:33:52 it was still compiling (aura-cli). The file `~/.aura/cloud/bin/aura` is still the old one, from 17:41Z Dec 4, and contains `37271e947176` (q1001).

**Runners: all three are still on q1001.** There are three runners: aura-queue-8ca31cee, aura-queue-32baa0e9 and aura-queue-8ecc1b6e. Each `/health` reports git_sha `37271e947176` and build `7e3d8e3a1e8b80b5`.
- aura-queue-8ca31cee: started_at 2026-12-04T19:01:44Z. machine_booted_at is 2026-12-03T02:17:22Z, exactly the reference time and not newer, so this machine has not really rebooted.
- aura-queue-32baa0e9: started_at 00:05:24Z, booted 02:17:24Z Dec 3.
- aura-queue-8ecc1b6e: started_at 00:05:25Z, booted 02:17:22Z Dec 3.

**Why the runners won't update on their own.** The hub claimed the runners at 00:29:20, five seconds after its cloud rebuild began, and logged `outdated=false` for each one. At that moment the hub's cloud build was still the old binary, whose digest matches the runners' build. `outdated` is worked out only when a runner is linked (`factory/runner/start.rs:125`, from `CloudHub::runs_other_build` in `hub/queue_runner.rs`). The supervisor's upgrade step (`supervisor.rs`, `upgrade`) reads only that saved value. Nothing checks again once the rebuild finishes, so the runners are not waiting to drain: they will stay on q1001. They update only when something links them again: a recycle for trouble, a Stop and start, or another app restart after the cloud build is done.

**Cloud nodes: none running an old build right now.** `~/.aura/cloud/placements.json` shows every placed agent machine asleep. aura-harness is placed locally; only the wilder project is placed in the cloud. The one node starting now, RUS405 (boot boot-1796430709141-1), is held at "waiting for the cloud binary to finish rebuilding, so this machine starts on the new aura build" (limit 300 s). Sleeping nodes get the hub's build when they wake (`node_update.rs`, `needs_update`).

## Final check before reporting

Read-only, a few minutes later:
- Check whether `~/.aura/cloud/bin/aura` was replaced and now contains `b545e3d310b7`, and read the end of `aura.build.log`.
- Run `/health` on the three runners again to see whether any has changed build.
- See whether RUS405's boot went on to the new build or timed out, and read its node's `/health` if it is up.
- Grep `aura.log` after 00:29 for any runner recycle, drain or upgrade line.

Then send COO2 the short report. Lead with this: the hub is on main (q1071+), the runners are still on q1001 with no upgrade coming, and new nodes are waiting for the cloud rebuild. Include the evidence above and the start-time gap that explains the runners.
