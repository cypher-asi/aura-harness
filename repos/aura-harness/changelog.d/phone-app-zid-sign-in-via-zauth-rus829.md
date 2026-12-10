### The phone app signs in with zID through zauth

##### Changed

- The AURA phone app (`aura-mobile`, the iPhone host) signs in with zID: an email and password through zauth (`https://zauth.zero.tech`) with OPAQUE, using the desktop's own client (`aura-auth-zid`), so the password never leaves the phone. Its zID access token is the bearer for aura-api's device relay, so the phone reaches the desktops signed in with the same zID account, and the phone link works end to end.
- The phone keeps the whole zauth session (the iPhone in the Keychain item `zid-session`), renews the 15-minute access token before a call that finds it under a minute from expiry and once more when aura-api refuses it, and keeps every renewal since refresh tokens rotate. A session zauth no longer renews signs out; an unreachable zauth keeps the session while its token lasts. Sign out revokes the session at zauth.
- With no aura-api named at build time, the iPhone app and `aura-mobile-preview` use `https://api.aura.ai`, as the desktop does.

##### Removed

- The phone's zOS sign-in (`zosapi.zero.tech`). Nothing is migrated: a zOS token an earlier build kept is deleted from the Keychain, never used, and the user signs in again with zID.
