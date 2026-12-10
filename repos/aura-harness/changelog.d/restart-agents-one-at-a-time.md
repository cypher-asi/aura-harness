### Agents come back one at a time after a restart

##### Changed

- After a restart, agents come back one at a time: the cloud turns
  followed again, the turns the quit cut short, the agents that still
  owe reports and the restored queues. The next one starts once the one
  before has loaded (its model's first output, or its machine up), or
  after 3 minutes at most. Before, all of them loaded at once, and with
  many agents the computer could crash. A cloud reconnect later in a run
  starts its queued agents the same way. See `docs/performance.md`.

##### Fixed

- The desktop app no longer freezes ("Not Responding") at launch when a
  git fetch's ssh asks for a passphrase or host key. The app ran in a
  background process group on the terminal it was launched from, and
  the kernel stopped the whole group when ssh opened that terminal. It
  now takes a session of its own as it starts, with no terminal, so
  such a prompt fails instead. See `docs/app-supervisor.md`.
