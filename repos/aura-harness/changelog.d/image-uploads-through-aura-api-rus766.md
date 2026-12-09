### Chat uploads go through aura-api; the app holds no Blob token

##### Changed

- The durable copy of each uploaded image or file goes to aura-api
  (`PUT /v1/uploads/<upload id>/<name>`), signed in with your zOS token,
  and is read back from there (`GET`) when the local copy is gone.
  aura-api holds the Vercel Blob token. Its URL is `AURA_API_URL`
  (`https://aura-api.onrender.com` by default). Without a zOS sign-in
  uploads stay on this computer.
- When aura-api can't take a copy, the message is still sent from the
  local copy and the chat says why: the sign-in was refused (HTTP 401),
  aura-api couldn't be reached at its URL, it timed out, or it refused the
  file. See `docs/attachments.md`.

##### Removed

- The app no longer reads `BLOB_READ_WRITE_TOKEN` or
  `<data dir>/private-blob.token`, and `aura provision-private-blob` is
  gone. A `BLOB_READ_WRITE_TOKEN` left in a `.env` is still never passed to
  agent shells.
