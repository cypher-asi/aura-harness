### Docs: the third runner reboot check is recorded

##### Changed

- Docs: recorded the third runner reboot check (RUS362) under item 4 of
  `docs/merge-queue-roadmap.md`. The runner is now on `ffb803bc` (q977)
  and landed q986 to q990 at lease epoch 11, but its machine hasn't
  booted since 2026-12-03, so the boot start still needs a real reboot.
  `docs/merge-queue-runner.md` §3 now says a wake from hibernation keeps
  `machine_booted_at`, so it reads as a node restart, not a boot.
