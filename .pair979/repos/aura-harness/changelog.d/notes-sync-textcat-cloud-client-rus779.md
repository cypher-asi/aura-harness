### Notes sync with textcat's cloud

##### Added

- Notes syncs a folder with textcat's cloud. `s` on a root in the
  terminal's Notes list turns it on (off by default), using the library
  named after the folder or making it; `s` again turns it off. The root's
  row shows the state. Sync signs in with Aura's zOS session and asks for
  the email and password when there is none; a 401 pauses it until the
  next sign-in.
- `aura-store-notes::sync` runs textcat's pass: pull the changes feed
  (in full every 10 minutes), scan with SHA-256 hashing only changed
  files, decide against each path's base version, receive (verified
  downloads, tombstones to the Notes trash, conflict copies named
  `<stem> (conflict <device> <YYYY-MM-DD HHMM>)<.ext>`), send
  (upload-urls, PUTs, commits in batches of 200), keep the cursor.
- `sync::http::HttpCloud`, the client for textcat's `/api/v1` with 10 s /
  300 s timeouts and 6 parallel transfers (`TEXTCAT_CLOUD_API_URL`
  overrides the base URL), and `sync::stub::StubCloud`, a local server
  that enforces the contract for tests.
- `NotesRequest::SetSync`/`StopSync` and `NotesUpdate::Sync`.
