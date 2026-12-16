### Snapshot build progress names what cargo is still building

##### Changed

- Project snapshot builds run with cargo's progress bar drawn on the
  pipe, and each `snapshot build progress` line in aura.log now carries
  `units` (built of total) and `running` (what cargo is building). A
  healthy cold build is silent for about 4 minutes while librocksdb-sys
  compiles RocksDB and 2 minutes on the `aura` binary. Before, those
  stretches looked like a hang. Now the line names what is running.
- Build failure messages leave out the progress bar text that cargo
  draws over: compiler errors are still found and shown first.

##### Added

- `docs/cloud-snapshot-builds.md`: the numbers measured after the fast
  snapshot change, covering warm builds on the last snapshot (4 min, with
  2 s of history upload), a cold build replay (11 s light, 18 min full)
  and a member that starts 15 s after its machine is forked.
