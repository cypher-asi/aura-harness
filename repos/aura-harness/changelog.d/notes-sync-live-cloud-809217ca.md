### Notes sync matches textcat

##### Fixed

- Notes sync no longer uploads `node_modules`, `target` or `.git`
  folders, never reads a file over 25 MiB (it is left alone, without a
  conflict copy), and no longer deletes from the cloud a dot-file it
  brought down. All three as textcat does.
- Conflict copies name the device as textcat does (`/ \ : ( )` and
  control characters dropped, at most 40 characters).

##### Added

- Ignored live tests of Notes sync against textcat's cloud
  (`cloud::live::`, run with `AURA_NOTES_LIVE_TOKEN`), and
  `docs/notes.md` records what was checked: the zOS token lasts about a
  year, and a zOS outage reads as offline, not signed out.
