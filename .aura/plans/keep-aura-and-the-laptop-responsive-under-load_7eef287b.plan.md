---
name: Keep Aura and the laptop responsive under load
overview: Protect typing, scrolling and other applications first. Show what is running where, give the user immediate control over new local work, then tune the desktop and background limits against measured stalls.
created_at: 2026-12-20T22:57:44Z
author: 2ec5ca26b7271dcd5764df4ea55351cb5c2fe8dd487472f7eec978e60a55405a
model: chatgpt/gpt-6.3-astra
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-16
todos:
- id: baseline
  content: Reconcile current main and pending work, inventory execution hosts and capture matched desktop and host baselines.
  status: pending
- id: diagnose
  content: Add bounded stall snapshots and verify their overhead and privacy.
  status: pending
- id: manual
  content: Connect manual local deferral and child accounting to RUS1020, reusing RUS1021 measurements.
  status: pending
- id: ui
  content: Remove measured idle and streaming bottlenecks while preserving input and event ordering.
  status: pending
- id: adaptive
  content: Validate pressure decisions in observation mode, then add gradual recovery and safe overrides.
  status: pending
- id: verify
  content: Compare paired results, verify recovery and correctness, and gate each rollout independently.
  status: pending
---

# Keep Aura and the laptop responsive under load

Protect typing, scrolling and other applications first. Show what is running where, give the user immediate control over new local work, then tune the desktop and background limits against measured stalls.

## Todos

- [ ] Reconcile current main and pending work, inventory execution hosts and capture matched desktop and host baselines.
- [ ] Add bounded stall snapshots and verify their overhead and privacy.
- [ ] Connect manual local deferral and child accounting to RUS1020, reusing RUS1021 measurements.
- [ ] Remove measured idle and streaming bottlenecks while preserving input and event ordering.
- [ ] Validate pressure decisions in observation mode, then add gradual recovery and safe overrides.
- [ ] Compare paired results, verify recovery and correctness, and gate each rollout independently.

<!-- end of generated header: edit below -->

## What we know

The whole machine crawling and Aura missing frames can look alike. The earlier **7.5 W / 400 MHz** observation is evidence of severely reduced CPU capacity on that laptop at that time. Even modest work can then crowd out other applications. It does not show that Aura caused the restriction, why it occurred, or that it explains every stall. No current laptop measurements are available from this cloud workspace.

Source baseline: the supplied main snapshot `1adb55a96` (q1767). Paths below are under `repos/aura-harness` unless noted. Recheck the delta against main before implementation.

- **Local load can multiply.** `aura-exec-tools/src/fs_tools/cmd/spawn.rs` defaults Cargo to half of available parallelism per command unless overridden. Two builds can already request roughly the whole CPU. That is not a machine budget or a limit on linkers, nextest, test threads, Git or other children. Queue checks have a separate spawn path in `aura-exec-merge-queue/src/checks/mod.rs`. Root `.aura/merge-queue.toml` and `.aura/queue-check.sh` scope and batch checks, but broad changes can still build all targets and run tests. Batch size four does not mean four simultaneous builds.
- **Location matters.** A cloud member's compiler and a cloud runner's checks use their own CPU, memory and disk. Local agents, local pre-ship/check execution, terminals, sync, persistence and display consume resources on their actual host. Remote activity can drive local event processing and repaints. Identify the executing host, not just who requested the job. `docs/merge-queue-runner.md` describes explicit hand-back, not automatic local takeover on missed polls. Stopping a runner can move work onto the laptop.
- **The desktop already paces work.** `aura-desktop/src/shell/window/{mod,inbox}.rs` uses a timed wait and a 4 ms command budget. Neither bounds a single expensive update or guarantees timely presentation. `docs/performance.md` reports historical terminal UI frames up to 37 ms with mixed content and loop key waits of 9–20 ms p99 in a busy-host experiment. That harness did not measure native desktop presentation or real cloud sockets. Prior view eviction and session checkpointing already reduced retained memory; heap figures are not whole-machine RSS.
- **Still hypotheses:** idle wakeups, repeated layout or software painting, cloud bursts, queue log reads, mirror or checkpoint I/O, overlapping child trees, paging and disk contention. Do not label these a leak or blame a particular agent without matching a stall to its timeline.

## Immediate relief

Until controls land, avoid starting more local checks during a slowdown. Let running work drain, use an already configured and authorized remote runner for subsequent eligible work, and avoid moving the queue back locally. For manually launched builds, reduce jobs and test concurrency separately. Compare Aura and its children with total system load in the OS monitor. If clocks stay near 400 MHz under demand after work drains, check charger, power mode and cooling independently. Do not disable thermal safeguards, kill arbitrary processes or wipe targets and worktrees.

The first product control should be **Defer new local heavy work**, with an explicit Resume action. Show active versus waiting counts, owner, host, reason and next retry. Explain when an existing job is still consuming resources. Leave remote execution, interactive shells, saves, cancellation and queue coordination working. This is not a global queue pause.

## Phase 1: Catch intermittent stalls cheaply

Record a baseline before changing defaults. Add a bounded in-memory timeline on the executing host, using existing wake and process lifecycle hooks. Keep two minutes within 2 MiB. Sample off the UI thread every 2 seconds when active and at most every 15 seconds when idle. Use cheap OS counters, not periodic shell commands, process-wide scans or filesystem walks.

- Time input receipt, dispatch, command drain, layout, paint and present acknowledgement separately. Label submission-only timings as proxies. Track requested versus actual wakes, cause, visibility, renderer, oldest pending event, stream rate and queue depth. Count lateness only when work is due, not deliberate sleep or suspend.
- Split host totals, Aura processes and owned descendants by role and execution host. Use launch identity plus process start time or group, not PID alone. Include CPU time, runnable delay where available, memory headroom, private memory, swap/page-in deltas, disk latency, bytes and free space on relevant volumes. Record power state, effective clock and throttle indicators only where cheaply supported. Mark missing data unknown. Track unrelated load as unattributed, not Aura's.
- Freeze a window around a late input/frame or overdue loop heartbeat over 100 ms, including 15 seconds after recovery. Allow a manual “just stalled” marker. Rate-limit captures, keep only the latest three within a fixed total cap, and offer local, opt-in redacted export with no content, arguments, paths or credentials. No synchronous writes during pressure. Compare diagnostics off/on: under 0.5 percentage point of one core, under 8 MiB extra resident memory and under 1 ms p95 input regression.

## Phase 2: Protect the foreground

**Local work.** Reconcile pending RUS1020 build slots and RUS1021 worktree/build sharing with landed main. RUS1020 owns admission and slot accounting; feed it the manual hold and later a lower effective ceiling. RUS1021 owns reuse, isolation and cleanup; consume its usage measurements. No second semaphore, cache, pruning policy or worktree layout. If interfaces are not ready, ship diagnosis and UI work independently and defer dependent controls. Measure each change separately.

Inventory agent commands, queued checks, pre-ship, tests, background jobs and their descendants, including work outside Cargo. Verify which paths actually participate in slots. Apply conservative job and test fan-out to new managed local children within the shared allowance, respecting stricter settings and surfacing overrides. Avoid nested acquisitions. Keep user terminals observable but unmanaged. Audit child exit, pipe draining and cancellation across platforms: Unix process groups already exist, while the tool's Windows fallback kills only the direct child. Do not claim a slot is free while owned heavy descendants remain unaccounted for.

**Desktop.** At idle, identify the timers and invalidations that actually wake the window. Suppress unchanged or hidden redraws, schedule only visible animation deadlines and refresh once on reveal. During streaming, prioritize input and cancellation between bounded work slices. Coalesce only replaceable visual snapshots, batch contiguous deltas in order and flush the last update on completion. Preserve all durable events. If traces implicate layout, invalidate only changed visible rows and move expensive preparation to bounded workers with stale-result checks. If I/O dominates, defer redundant reads and batch replaceable refreshes, never durability barriers. Test focus, selection, scroll anchoring, spinner cadence, terminal echo and final transcript equality.

## Phase 3: Adapt and recover safely

Start in observation-only mode. Calibrate these proposed thresholds on the laptop, then offer automatic mode behind a reversible setting.

- After three consecutive active samples with CPU above 85% plus scheduler/input delay, low available RAM below 10% plus paging, or sustained disk stalls plus backlog, reduce new local heavy admissions one step and defer optional refreshes. Use native pressure signals where available. Low clock alone at idle is not pressure. Severe throttling under demand warrants a warning even when Aura is not the largest consumer.
- On critical OS memory pressure, unsafe free-space reserve or repeated severe stalls, hold new heavy starts immediately. Keep room for journal writes and checkpoints. Shed only reconstructible caches. Do not suspend running writers, change system power settings, silently relocate work or terminate builds. Missing metrics fall back to static limits, not unlimited operation or permanent suspension.
- Gate before claims, locks and check timers. Preserve queue order, heartbeats, leases, journal and retry semantics. A resource wait is neither a failed check nor a timeout. Reconcile ownership and pending work after restart or hand-back before admitting anything. Never replay an uncertain side effect automatically.
- After 30 seconds healthy with lower exit thresholds (CPU below 70%, memory above 15%, disk and input recovered for affected signals), restore one step per 30 seconds up to the configured ceiling. Keep manual holds until released. Age waiting work fairly, expose prolonged waits and allow a deliberate retry when safe. Disabling adaptation restores static limits without releasing manual holds or bursting the backlog.

## Before and after gates

After approval, compare the same release profile, laptop, power state, display, renderer, chat history and workload across at least five paired runs. Keep cold and warm caches separate. Compare idle visible and hidden, typing after quiet, long streaming code/tools with scrolling and switching, cloud-only traffic, then local queue plus agent children and recovery. Separate normal and naturally throttled sessions. Use recorded or synthetic pressure signals for fault cases, not deliberate overheating or disk exhaustion. Extend existing `chat_load_perf` coverage with native desktop timings and an independent lightweight host scheduling probe. Report p50/p95/p99, worst gap and counts per minute, including outliers.

| Outcome | Proposed release gate on normal hardware |
|---|---|
| Quiet desktop | Settled idle under 1% of one core averaged over five minutes, no continuous hidden redraws, first input to presentation p95 ≤50 ms. |
| Busy desktop | Streaming input p95 ≤50 ms and p99 ≤100 ms; halve stalls over 100 ms where present. Visible stream freshness p95 ≤150 ms. |
| Rest of computer | Under matched local load, reduce independent probe p99 delay by at least 30% if above 50 ms, otherwise keep it ≤50 ms. Report CPU by owner, peak memory, paging, disk latency and bytes; no sustained growth across five identical settled cycles. |
| Work and recovery | No lost or duplicated events, jobs or landings, orphaned managed children or pressure-induced check failures. Resume first eligible work within 35 seconds of sustained recovery. Healthy-state completed checks/hour within 10% of baseline. |

For throttled sessions report relative improvement and residual limits separately, not a normal-speed promise. Test hysteresis, missing counters, manual holds, cancellation, restart, low disk and runner hand-back with deterministic clocks and fixtures. Retain existing correctness and count-based regressions in CI; keep timing comparisons on matched hardware. Roll out diagnostics, manual controls, targeted UI fixes and automatic limits independently. Revert any failing component without disturbing running work.

## Decisions

Prioritize the laptop's foreground over maximum background throughput. Make placement and waiting visible, keep cloud policy independent, and require measured benefit before enabling adaptive limits by default. If a stall persists with little Aura activity, report the host evidence rather than adding more throttles.
