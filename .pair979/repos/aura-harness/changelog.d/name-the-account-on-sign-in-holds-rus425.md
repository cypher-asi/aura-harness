### Held members name the account to sign in again

##### Changed

- A member held on a refused sign-in or a plan limit now names the linked account it is held on: the provider, the plan tier when known and the email (`Claude Max, ann@example.com`). Its row says `Waiting for sign-in · Claude Max, ann@example.com` (a plan-limit hold now has a row of its own, `Waiting on a plan limit · …`), its chat says which account to sign in again and with which `/login`, and its peers' view and the coordinator's member list (`held: sign-in (…)`) name it too. This covers both the desktop app and the terminal.
- The "Members held until you act" post and the coordinator's notice group held members under one heading per account, so members on different Claude or OpenAI accounts are told apart. A hold whose error names no account is listed last under "Account unknown (the error doesn't name one)"; Aura never guesses one.
- Their reason is a short plain sentence ("the access token was revoked (401)") instead of the provider's raw error JSON.
- When every linked account of a plan refuses a call, the error now names those accounts; it never holds a token.
