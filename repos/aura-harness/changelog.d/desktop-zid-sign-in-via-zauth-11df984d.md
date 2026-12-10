### Sign in with zID through zauth; the zOS sign-in is removed

##### Changed

- `aura login` and `/login` sign in with zID: email and password through zauth (`https://zauth.zero.tech`) with OPAQUE, so the password never leaves this machine. The session is kept in the OS keyring (fallback `~/.aura/zid.json`, sealed), its 15-minute access token is renewed before it expires (one aura process at a time, so a rotated refresh token is never spent twice), and `aura logout` revokes it at zauth.
- The zID access token is the app's one bearer: attachment uploads and the phone link to aura-api (which now accept it), and aura-router, aura-gateway and billing, which refuse it until they accept zauth tokens (see "Signing in" in the README).
- Plan links, cloud machines and aura-db personal organizations are owned by the zID identity (`zid:<identity id>`). `aura auth move --to-zid` replaces `--to-zos`.
- Chat attachment uploads and the phone link reach aura-api at `https://api.aura.ai` when `AURA_API_URL` is unset, as Notes sync does; `AURA_API_URL` only names another deployment.
- Notes sync, which now goes through aura-api, signs in with the zID token, asked for (and renewed) before each pass.

##### Removed

- The zOS sign-in (`zosapi.zero.tech`, `aura-auth-zos`, `aura login zos`). Nothing made under zOS ids is migrated: zOS-owned plan links are dropped, cloud machines placed under a zOS user belong to nobody signed in, and the stored zOS session is deleted at the first zID sign-in or sign-out.
- `E2E_ZOS_EMAIL` and `E2E_ZOS_PASSWORD` became `E2E_ZID_EMAIL` and `E2E_ZID_PASSWORD`.
