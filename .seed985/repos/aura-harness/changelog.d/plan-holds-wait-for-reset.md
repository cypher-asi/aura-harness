### A spent plan waits for its reset, and the desktop window writes the app log

##### Fixed

- An agent held on a plan limit whose error says when it resets (`it
  resets in 1d 3h`) now waits until then, or until the user signs in or
  links an account. Before, any other agent's model call working let it
  go: it was told the limit had cleared, its turn failed on the same
  limit, and this repeated, spending a cloud turn and adding a failure to
  its chat each time. A limit that names no reset still ends once any
  model call works. The chat's note and the coordinator's word on a held
  member say which of the two it waits for.
- The desktop window writes its log to `~/.aura/logs/aura.log`, masked
  and rotated as the terminal app's is, as well as to stderr. A
  coordinator's `member_log` with the `app` source now shows what the
  desktop did, not a stale file from the last terminal session.
