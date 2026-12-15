### The sessions' copy in Postgres (Phase 5, sessions and chat notes)

##### Added

- Session checkpoints, each agent's `current` pointer and its chat notes
  (the files under `<data dir>/sessions`) are copied to Postgres, sealed,
  in every mode that syncs, and `aura db verify` reports them as the
  `sessions` store. A file up to 64 KiB is its row; a larger one goes in
  8 MB chunks, compressed and sealed, into the content-addressed `blobs`
  table, one copy per content; one over 50 MB stays a file whose hash and
  path the row keeps. An interrupted copy resumes with only the chunks
  and rows still missing, and a file rewritten mid-pass waits for the
  next one. Primary starts only when they verify too. The default stays
  `off`; nothing is copied down or deleted locally.
