---
name: Lean channel member refreshes
overview: Avoid building and discarding the Agents panel while refreshing channel members.
created_at: 2026-12-22T03:25:33Z
updated_at: 2026-12-22T04:00:55Z
author: 5b4ff0cc8e0953d502445d167e786818653045e8da2df39489fb16e9a1eb5b44
model: chatgpt/gpt-6.3-astra
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-45
todos:
- id: measure
  content: Add a repeatable comparison to the load harness.
  status: pending
- id: reduce
  content: Move member rows and skip discarded project work; check parity.
  status: pending
- id: verify
  content: Compare workloads, check and ship.
  status: pending
---

# Lean channel member refreshes

Avoid building and discarding the Agents panel while refreshing channel members.

## Todos

- [ ] Add a repeatable comparison to the load harness.
- [ ] Move member rows and skip discarded project work; check parity.
- [ ] Compare workloads, check and ship.

<!-- end of generated header: edit below -->

## Approach
Keep the same tree walk, including comparison ancestry. Move the member rows rather than cloning them, and skip folder checks and activity/status reads for rows that would be discarded. Leave full lists, event scheduling, delivery order, saved state and replay alone.

## Paired measurements
From `repos/aura-harness`, run `cargo test --offline -p aura-app --lib --config 'profile.dev.package."*".opt-level=0' channel_refresh_pairs -- --ignored --nocapture`. Repeat with `--features dhat-heap` before the filter to measure allocation separately. These are unoptimized test builds on a two-CPU Linux VM, not production timings.

Each disposable channel has four local and four simulated cloud members, plus eight archived agents. The idle case runs probes and refreshes without turns. Busy adds the mock local assignment drivers and cloud streaming path. The full-list baseline and member-only path alternate first position against the same running hub. A probe queues immediately before each synchronous refresh on the real loop; this measures delay when queued behind this work, not general input latency.

| Channels | Load | Refresh thread CPU ms / 200 | Allocated MB / 3 | Probe p50 ms | Probe p99 ms |
|---|---|---:|---:|---:|---:|
|4|Idle|47 → 34|1.03 → 0.45|0.84 → 0.69|2.29 → 1.81|
|4|Busy|137 → 78|1.05 → 0.46|2.51 → 1.96|3.67 → 2.26|
|20|Idle|815 → 628|4.60 → 2.04|6.02 → 5.27|10.66 → 8.93|
|20|Busy|1396 → 1033|5.29 → 2.39|8.29 → 6.61|15.99 → 12.36|

CPU is sampled from thread scheduler counters, which are coarse for short refreshes. Allocation counts include other threads during the measured windows; they measure transient demand, not RSS. Each timing path delivered all 200 probes per case. Regression coverage compares complete maps after title and archive changes.
