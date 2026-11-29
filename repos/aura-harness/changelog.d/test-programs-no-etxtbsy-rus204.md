### Fake programs in tests no longer race other tests ("Text file busy")

##### Fixed

- Tests that wrote a fake `gh` and ran it right away sometimes failed
  with "Text file busy" when other tests were starting programs at the
  same time. The merge queue's test of a refused GitHub sign-in failed
  that way in the queue.
  - **Cause:** a child process forked on another thread keeps a copy of
    the file's write handle until it starts its own program.
  - **Fix:** the fake programs are now written by a separate `sh`
    process, so the test process never holds them open. This replaces
    the earlier wait-and-retry workaround.
  - **Test:** a new test writes and runs 200 programs while four
    threads keep forking. It fails with a plain write and passes with
    this one.
- `cargo clippy -p aura-exec-merge-queue -- -D warnings` passes again:
  the queue's `gh` runner, 57 lines, is split into three short
  functions.
