### The app no longer freezes when the OS keyring is locked or stuck

##### Fixed

- After gnome-keyring-daemon crashed and restarted, the app could freeze
  until its watchdog restarted it: reading a saved sign-in waited, on
  the app's own worker threads, for an unlock prompt that could wait a
  year. Keyring calls now run on a thread of their own and give up
  after 5 seconds with a clear error ("the OS keyring did not answer
  within 5s", "the OS keyring is locked"). Requests that need a token
  say to try again instead of hanging, and the signed-in zOS account
  keeps showing while it is read again in the background.
- aura never opens a keyring unlock prompt. A locked keyring counts as
  unavailable for now. A token saved while it is locked goes to the
  sealed fallback file and is read from there until the keyring takes
  it again, so a refreshed sign-in is not lost.
- Callers waiting on the same keyring entry share one read, and while
  the keyring is stuck new calls fail at once instead of queueing.

##### Security

- Keyring sessions on Linux are now encrypted (Diffie-Hellman, as the
  Secret Service supports) instead of plain, and the app keeps one
  session instead of opening a new connection for every read.
