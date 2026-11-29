### A Claude sign-in no longer gets revoked by aura's own refreshes

##### Fixed

- Cloud agents kept failing with `401 OAuth access token has been
  revoked` while you were signed in. Every aura process (the terminal,
  the desktop app, `aura -p`, the cloud hub) refreshes your plan's token
  from the same sign-in. Since the cloud hub started refreshing early,
  two of them could refresh at the same moment. Claude's refresh tokens
  work only once, so the second refresh reused a spent one, and Claude
  revoked the whole sign-in, including the token just issued. A refresh
  now holds a lock that every aura process honours (under
  `~/.aura/auth/locks/`), and the next process reads the new token
  instead of refreshing again.
- A token the model refuses as revoked is now refreshed on its next use,
  and the cloud machines get the new one on the hub's next sync (within
  two minutes). It used to be sent again after every pause until it
  expired hours later. If Claude refuses the refresh too, you're asked
  to sign in again.
