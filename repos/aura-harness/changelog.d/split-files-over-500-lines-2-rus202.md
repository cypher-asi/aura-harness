### Every source file is back under 500 lines

##### Changed

- `scripts/check_file_size.sh` passes again. Fourteen files over the
  limit were split into submodules with the same behaviour: the hub's
  mail router, the factory service's reports, the desktop's brush,
  paint tests, scene tests, shell pacing and tab bar tests, the
  terminal's off-screen agent views and to-do drawer lines, and the
  list row cells and list row and theme tests. The four channel
  updates (`ChannelPost`, `SetChannelPosts`, `SetPostSummaries`,
  `SetMergeQueue`) move under `UiCommand::Channel(ChannelCommand::…)`.
  Most of the splits are RUS212's.
- The judge's pinned requests and the `aura login`/`aura logout` help
  snapshots follow main's multi-account change, which left them stale.
