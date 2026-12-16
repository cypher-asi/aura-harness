### Uploads through aura-api

aura-api keeps the desktop app's chat attachments in the private Vercel Blob store, so the Blob token lives only on the server and the app uploads with the user's zOS sign-in.

##### Added

- `PUT /v1/uploads/{upload_id}/{name}` keeps an image (`image/png`, `image/jpeg`, `image/gif` or `image/webp`, at most 3.75 MiB, checked against its signature) or any file (`application/octet-stream`, at most 10 MiB) under the caller's own owner key; `GET` reads it back. Another user's upload is 404.
- Errors `INVALID_UPLOAD` (400), `TOO_LARGE` (413), `UNSUPPORTED_MEDIA_TYPE` (415), `UPLOADS_UNAVAILABLE` (503, no `BLOB_READ_WRITE_TOKEN`), `BLOB_ERROR` (502) and `BLOB_TIMEOUT` (504).
- `AURA_API_BLOB_TIMEOUT_SECS` (30 s) bounds each Blob call. A `BLOB_READ_WRITE_TOKEN` not of the form `vercel_blob_rw_<store id>_<secret>` stops the service at start.
