### The coordinator chooses where a new member runs

##### Added

- `assign` takes an optional `placement`, `local` or `cloud`, for a new
  member started with `agent`. It runs there whatever its channel's
  setting: a cloud member in a local channel, or a local member in a
  cloud channel. Left out, the member follows the channel as before.
- The choice is kept on the member's channel row, so the member keeps
  running there for later work (a fix sent with `to`, a `fresh` restart)
  and after the app restarts. `cloud_status` and `cloud_replace` see where
  it really runs.
- `assign` refuses, saying why, rather than falling back: `cloud` when no
  boxd key is set up, `cloud` in a channel without a project, and
  `placement` given with `to`. `local` is never refused.

##### Changed

- A member whose cloud start fails now says "This member runs only in
  the cloud", which also holds for a cloud member of a local channel.
