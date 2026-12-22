# Interaction cost during streaming

On a two-vCPU Linux VM, compare `3cd976612` with just the benchmark added against the optimized code. From `repos/aura-harness`:

```sh
CARGO_PROFILE_TEST_OPT_LEVEL=1 CARGO_PROFILE_TEST_DEBUG=0 cargo test -p aura-ui-terminal --test it --no-run
# Use the printed test binary, not cargo, to measure peak process RSS.
AURA_LOAD_AGENTS=64 AURA_BURST=8 AURA_PERF_ENTRIES=300 /usr/bin/time -f '%M' "$binary" streaming_interactions --ignored --nocapture
```

Two warmed channels each have the indicated number of history entries, including tool results, tables and code. Other agents have only the running turn. Each frame applies the indicated number of `go ` deltas per agent in round-robin order (one growing unbroken paragraph, a stress case for wrapping). Zero keeps turns running but starts no streams. Each frame then types a character, pages up or alternates channels, ticks and draws to a 200×60 TestBackend. Switch includes a synthetic immediate acknowledgement. The fixture checks typing, scroll, active IDs and both final replies.

Each cell is before → after, median of three process runs with alternating order. Times in µs are nearest-rank p50/p95. Apply is the hot path (300 samples); interaction columns include apply through draw (100 each), not command creation, transport, OS input dispatch or screen presentation. This is not a desktop idle CPU or input-to-photon measurement. Busy means two additional unpinned `yes >/dev/null` processes throughout; otherwise no intentional competitors. CPU/wait are total test-thread runtime/run-queue delay in ms from Linux schedstat around the 300-frame loop, including fixture overhead, excluding setup and other threads. Zero means under 1 ms. Peak RSS includes setup.

Agents × burst | Entries | CPU load | Apply | Type | Page up | Switch | CPU/wait | RSS KiB
---|---|---|---|---|---|---|---|---
64 × 0 | 300 | none | 0/0 → 0/0 | 1595/1816 → 1577/1699 | 1656/1841 → 1630/1785 | 1660/1850 → 1649/1753 | 490/0 → 481/0 | 60420 → 60256
8 × 8 | 300 | none | 53/68 → 23/30 | 2171/2631 → 1822/2024 | 2259/2713 → 1872/2087 | 2281/2682 → 1911/2139 | 668/0 → 561/0 | 61336 → 59968
64 × 1 | 300 | none | 60/76 → 25/37 | 1745/1887 → 1667/1797 | 1805/1931 → 1714/1861 | 1807/1961 → 1723/1886 | 533/0 → 507/0 | 60576 → 60008
64 × 8 | 300 | none | 455/558 → 173/209 | 2609/3149 → 2035/2262 | 2645/3192 → 2067/2330 | 2716/3260 → 2136/2459 | 835/0 → 651/0 | 62456 → 61196
64 × 8 | 1000 | none | 458/531 → 174/202 | 3185/3647 → 2546/2850 | 3196/3694 → 2586/2842 | 3360/3800 → 2699/3038 | 1000/0 → 817/0 | 133768 → 133272
64 × 8 | 300 | busy | 456/4464 → 172/217 | 2688/6901 → 2049/6189 | 2801/7014 → 2098/6161 | 2834/7126 → 2159/6548 | 818/313 → 644/292 | 62628 → 61240
64 × 0 | 300 | busy | 0/0 → 0/0 | 1605/5642 → 1588/5689 | 1667/5744 → 1651/5729 | 1676/5705 → 1674/5805 | 489/181 → 482/196 | 60388 → 60060

At 512 deltas/frame, in-place continuation of parked streams and borrowing markdown runs cut apply time by about 62% and median interaction time by about 21–22%. With one delta per agent or no stream, other drawing work dominates. Contention still adds roughly 4 ms to p95 even without streaming; lower CPU work does not eliminate scheduling delay. Small RSS differences are not evidence of lasting memory savings.
