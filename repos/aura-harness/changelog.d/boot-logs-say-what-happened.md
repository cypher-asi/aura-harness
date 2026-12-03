### Every cloud machine boot says what happened, in a journal kept for weeks

##### Added

- A boot journal, `AURA_HOME/logs/boots.jsonl`: each cloud machine boot
  (a start, a move to the cloud, a wake, a reconnect, a node update, a
  replacement, a machine destroyed, an agent brought back) writes a
  record as it begins and as it ends. The end record says who it was
  for (the agent, its project and its channel), what started it, which
  build of the app ran it and how many boots ran at once; then each
  stage's time and outcome, what each stage waited on and for how long
  against its limit, what it found out about the machine and the
  snapshot, how far each stage got and the last lines of its output. A
  boot cut short by the app quitting still writes its end. The journal
  holds boots only, so it covers weeks of them where the app's log
  covers hours.
- `docs/boot-logs.md`: where boot logs are, what each record field and
  log line means, and `jq` recipes for agents to find the failing,
  slowest and longest-waiting stages across days, builds and channels.

##### Changed

- Each boot's lines in `aura.log` carry the boot's id, kind and agent,
  and so do the engine's lines for a turn, a run followed, mail and a
  snapshot build, so one boot's story can be read on its own while
  others run. What a boot waits on, what it finds out and what it plans
  are logged too, and its end sums it up in one line.

##### Fixed

- On the desktop, the fields of a span written to `aura.log` carried
  terminal colour codes.
