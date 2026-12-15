### `/local` works when a cloud machine can't be reached

##### Fixed

- `/local` failed for a cloud agent whose machine boxd's proxy answered
  with a 502 on every call. Bringing an agent back means sealing it on
  its machine and copying its records and work home, all through that
  same proxy, so the move could never finish. Those calls are still
  retried as before. If they keep failing, the move now goes straight
  to the machine through boxd's own command API, which doesn't use the
  proxy, and copies everything home that way.

##### Added

- When nothing reaches the machine, `/local` destroys nothing. It says
  what moving anyway would lose: uncommitted work on the machine, commits
  it hasn't pushed, and anything it recorded since the last copy.
  Committed work that was pushed is safe. `/local force` then moves the
  agent anyway: it keeps everything already copied and the changes saved
  at the machine's last sleep, fetches any commits it still can, then
  destroys the machine.
- `/cloud destroy` destroys a stuck agent's machine. The first time, it
  says what that loses; run it again within ten minutes to confirm. The
  agent keeps its identity, records and owed reports, and `/cloud`
  places it on a fresh machine.
