### Boot records name the commit they were built from and count a boot from its first stage

##### Fixed

- A boot record's `app.git` was always empty: the build never said which
  commit it came from. The app is now stamped with the commit it is
  built from (or `AURA_GIT_SHA` when set), so boots of one build can be
  compared with another's.
- A boot whose first stage the engine began before its console appeared
  (a turn's reconnect) recorded that stage as longer than the whole
  boot. Its record now counts from when the stage really began, and says
  by how much in `lead_ms`.
