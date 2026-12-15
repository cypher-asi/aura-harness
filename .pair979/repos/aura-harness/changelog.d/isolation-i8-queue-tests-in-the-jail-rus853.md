### Queue checks in a jail; agents' tokens without `workflows`

##### Security

- A cloud merge queue runner runs every build, test and pre-ship check,
  and every rerun of one, as the `aura-build` user in systemd units: a
  clone of its own under `/var/lib/aura-build/checks/`, the node's home
  (its GitHub placeholder, `gh` login and data) out of sight, no network
  while the check runs, nothing writable but the jail's own folder. A
  jail that can't run a check holds the queue as runner trouble; it never
  falls back to running the check unconfined. `AURA_QUEUE_JAIL=0` on the
  hub turns it off.
- Agents' GitHub App tokens ask for `contents` and `pull_requests` only,
  no longer `workflows`. The queue runner gets a token of its own
  (`AURA_GHQ_<install>_<repo>`) that keeps `workflows`, so a person's
  workflow change still lands through the queue.

##### Changed

- `.aura/queue-check.sh` skips the website's `npm ci` with a note when
  the queue says it runs offline (`AURA_QUEUE_OFFLINE=1`), and
  `rust-toolchain.toml` lists the `wasm32-unknown-unknown` target, which
  the jail installs before its checks.
