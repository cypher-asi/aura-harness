### Desktop attachment uploads check the session after a 401

##### Added

- When aura-api rejects an attachment upload with HTTP 401, the desktop
  app now checks `/v1/me` with the same sign-in. `aura.log` shows whether
  both routes rejected the session, only the upload did, or the check was
  inconclusive. The message still goes with the local copy.
