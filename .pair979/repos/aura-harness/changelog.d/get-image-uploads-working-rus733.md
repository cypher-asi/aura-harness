### Image uploads work again, stored in Vercel Blob

##### Fixed

- Sending a message with an image or file no longer fails with
  `Message not sent: private Blob: cannot read <data dir>/private-blob.token`
  on a computer without that file. Uploads are kept in the data dir and
  reach the model, for local and cloud agents.
- Pasting an image in the desktop app works without `wl-clipboard` or
  `xclip` installed: the app reads the clipboard's image itself.

##### Changed

- Uploads go to the project's private Vercel Blob store when the app has
  its read-write token, `BLOB_READ_WRITE_TOKEN`, in `.env.local` or `.env`
  (the starting folder and those above it, then `AURA_HOME`), in its
  starting environment, or in a hub's `private-blob.token`. The token is
  held in memory and never passed to agent shells or logged. A rejected
  Blob upload names Vercel's HTTP status and error code. See
  `docs/attachments.md`.
