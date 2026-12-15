### A locked OS keyring no longer stops the app from starting

##### Fixed

- On auto-login Linux desktops gnome-keyring starts locked, and the app
  exited at startup with "the OS keyring is locked": the key of its
  encrypted database could not be read. The app now starts, says the
  keyring is locked (a `Keyring:` notice and the status line), and
  makes no new key and changes nothing while it waits.

##### Added

- `/unlock-keyring` (Unlock keyring in the `/` menu, `/unlock` for short)
  shows the OS keyring's unlock prompt. It is the only thing that does:
  aura's background keyring reads still never prompt. The prompt waits
  up to a minute, off the app's async threads. Once unlocked, the
  encrypted database and your agents open without a restart. Used
  mid-session, it reads saved sign-ins and plan tokens again.
- `aura -p` and `aura db verify` never prompt; with the keyring locked
  they fail with a message naming the unlock action.
