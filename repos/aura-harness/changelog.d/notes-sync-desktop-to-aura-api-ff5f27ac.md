### Notes sync goes through aura-api, not textcat

##### Changed

- Notes sync calls aura-api's `/v1/notes` routes (`https://api.aura.ai`,
  or `AURA_API_URL` when set) with the signed-in user's zID access token,
  asked for before every pass through `notes::NotesSignIn`. A synced
  folder is a library of the user, found or made by name. The sync model
  (versions per path, the changes feed, conflict copies, tombstones to
  the Notes trash, the retry policy) is unchanged.
- `aura-store-notes::sync`: `client::ApiCloud` replaces textcat's
  `HttpCloud`; `SyncCloud` asks which contents are missing, PUTs and GETs
  them by hash through aura-api, and commits all or nothing. `api` reads
  aura-api's `{"error":{"code","message"}}`; 408 and 503 count as
  offline. The largest file synced is 4 MiB (aura-api on Vercel).
- `aura_config::aura_api_env::aura_api_origin`: `AURA_API_URL`, else
  `DEFAULT_AURA_API_URL` (`https://api.aura.ai`).
- `NotesHandle::set_sign_in` takes an `Arc<dyn NotesSignIn>`. Until the
  zID session is on main, the app's sign-in hands out no token and sync
  shows "sign in to sync".

##### Removed

- textcat's cloud: `sync::http`, `TEXTCAT_CLOUD_API_URL`, the
  `x-textcat-device` header and the Notes device id, the presigned
  upload and download URLs, and `notes::zos_token`. Notes kept in
  textcat's cloud are not moved. textcat's local import (folders,
  Details, chats, settings) stays.
