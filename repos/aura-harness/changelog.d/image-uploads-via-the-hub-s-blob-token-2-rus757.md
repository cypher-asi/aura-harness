### Attachments are stored through the hub, which holds the Blob token

##### Changed

- The app no longer reads `BLOB_READ_WRITE_TOKEN`. Each image or file is
  sent to the hub (the Aura gateway at `AURA_GATEWAY_URL`) with the zOS
  sign-in, and the hub stores it in the private Vercel Blob store with the
  token from its own environment; reads the app has no copy for come back
  the same way. The token never reaches the app, agents or cloud machines.
- When the hub has no Blob token, isn't signed in to, is older than the
  attachment endpoints or can't be reached, the message is still sent
  with the app's own copy and the chat shows an error saying why. When the
  hub refuses an attachment (too large, wrong type, Blob failed), the
  message is not sent and the chat names the hub's HTTP status and code.

##### Removed

- `aura provision-private-blob` and `<data dir>/private-blob.token`, and
  reading `BLOB_READ_WRITE_TOKEN` from `.env.local`, `.env` or the
  starting environment. A token left there is still kept out of agent
  shells. Set it on the gateway instead (`docs/attachments.md`).
