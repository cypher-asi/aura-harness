### Chat attachments are stored on the gateway's private Vercel Blob store

##### Added

- `PUT` and `GET /v1/attachments/:upload_id/:name`: the desktop app
  stores and reads chat attachments through the gateway, which holds the
  private Vercel Blob store's `BLOB_READ_WRITE_TOKEN` in its environment.
  A user JWT is required; images are limited to 3.75 MiB of PNG, JPEG, GIF
  or WebP (by type and bytes), files to 10 MiB; objects are kept per user
  and never replaced; 120 requests a minute per user. Without the token
  the endpoints answer `503 BLOB_NOT_CONFIGURED`. The token is never
  logged or returned. See `docs/api.md`.
